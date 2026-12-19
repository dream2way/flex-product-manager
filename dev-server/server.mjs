import http from "node:http";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const DEFAULT_RUNTIME_DIR = path.join(__dirname, ".runtime");

const DEFAULT_PORT = Number.parseInt(process.env.FPM_DEV_PORT ?? "8787", 10);
const MAX_JSON_BODY_BYTES = 256 * 1024;
const ONE_DAY_SECS = 86400;

function ensureRuntimeKeys(runtimeDir) {
  const privateKeyPath = path.join(runtimeDir, "dev-signing-private.pem");
  const publicKeyPath = path.join(runtimeDir, "dev-public-key.spki.pem");
  const publicB64Path = path.join(runtimeDir, "dev-public-key.b64");
  fs.mkdirSync(runtimeDir, { recursive: true });
  if (fs.existsSync(privateKeyPath) && fs.existsSync(publicKeyPath)) {
    const privatePem = fs.readFileSync(privateKeyPath, "utf8");
    const publicPem = fs.readFileSync(publicKeyPath, "utf8");
    const publicKeyObj = crypto.createPublicKey(publicPem);
    const spkiDer = publicKeyObj.export({ type: "spki", format: "der" });
    const publicB64 = Buffer.from(spkiDer).toString("base64");
    fs.writeFileSync(publicB64Path, publicB64, "utf8");
    return {
      privateKey: crypto.createPrivateKey(privatePem),
      publicKey: publicKeyObj,
      publicB64,
    };
  }

  const { privateKey, publicKey } = crypto.generateKeyPairSync("ec", {
    namedCurve: "prime256v1",
  });
  const privatePem = privateKey.export({ type: "pkcs8", format: "pem" });
  const publicPem = publicKey.export({ type: "spki", format: "pem" });
  const spkiDer = publicKey.export({ type: "spki", format: "der" });
  const publicB64 = Buffer.from(spkiDer).toString("base64");

  fs.writeFileSync(privateKeyPath, privatePem, { encoding: "utf8", mode: 0o600 });
  fs.writeFileSync(publicKeyPath, publicPem, "utf8");
  fs.writeFileSync(publicB64Path, publicB64, "utf8");

  return { privateKey, publicKey, publicB64 };
}

function sha256Hex(buf) {
  return crypto.createHash("sha256").update(buf).digest("hex");
}

function signP256IeeeP1363(privateKey, messageUtf8) {
  const sig = crypto.sign("sha256", Buffer.from(messageUtf8, "utf8"), {
    key: privateKey,
    dsaEncoding: "ieee-p1363",
  });
  return sig.toString("base64");
}

// Minimal CRC-32 and Store-method ZIP builder (zero third-party deps)
const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buf) {
  let crc = 0xffffffff;
  for (let i = 0; i < buf.length; i += 1) {
    crc = CRC_TABLE[(crc ^ buf[i]) & 0xff] ^ (crc >>> 8);
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function buildZipArchive(files) {
  const localParts = [];
  const centralParts = [];
  let offset = 0;

  for (const entry of files) {
    const nameBuf = Buffer.from(entry.name, "utf8");
    const rawBuf = Buffer.isBuffer(entry.data)
      ? entry.data
      : Buffer.from(entry.data, "utf8");
    const compressed = zlib.deflateRawSync(rawBuf);
    const crc = crc32(rawBuf);

    const localHeader = Buffer.alloc(30);
    localHeader.writeUInt32LE(0x04034b50, 0);
    localHeader.writeUInt16LE(20, 4);
    localHeader.writeUInt16LE(0, 6);
    localHeader.writeUInt16LE(8, 8); // Deflate
    localHeader.writeUInt16LE(0, 10);
    localHeader.writeUInt16LE(0x5421, 12);
    localHeader.writeUInt32LE(crc, 14);
    localHeader.writeUInt32LE(compressed.length, 18);
    localHeader.writeUInt32LE(rawBuf.length, 22);
    localHeader.writeUInt16LE(nameBuf.length, 26);
    localHeader.writeUInt16LE(0, 28);

    localParts.push(localHeader, nameBuf, compressed);

    const centralHeader = Buffer.alloc(46);
    centralHeader.writeUInt32LE(0x02014b50, 0);
    centralHeader.writeUInt16LE(20, 4);
    centralHeader.writeUInt16LE(20, 6);
    centralHeader.writeUInt16LE(0, 8);
    centralHeader.writeUInt16LE(8, 10);
    centralHeader.writeUInt16LE(0, 12);
    centralHeader.writeUInt16LE(0x5421, 14);
    centralHeader.writeUInt32LE(crc, 16);
    centralHeader.writeUInt32LE(compressed.length, 20);
    centralHeader.writeUInt32LE(rawBuf.length, 24);
    centralHeader.writeUInt16LE(nameBuf.length, 28);
    centralHeader.writeUInt16LE(0, 30);
    centralHeader.writeUInt16LE(0, 32);
    centralHeader.writeUInt16LE(0, 34);
    centralHeader.writeUInt16LE(0, 36);
    centralHeader.writeUInt32LE(0, 38);
    centralHeader.writeUInt32LE(offset, 42);

    centralParts.push(centralHeader, nameBuf);
    offset += localHeader.length + nameBuf.length + compressed.length;
  }

  const centralBuf = Buffer.concat(centralParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(files.length, 8);
  eocd.writeUInt16LE(files.length, 10);
  eocd.writeUInt32LE(centralBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);

  return Buffer.concat([...localParts, centralBuf, eocd]);
}

function createSampleCepBundleZip(product, version, privateKey) {
  const pkgManifest = {
    schema_version: 1,
    format: "fpmpkg-zip-v1",
    id: product.id,
    name: product.name,
    version,
    description: product.description,
    kind: product.category,
    bundle_id: product.bundle_id,
    install_dir_name: product.install_dir_name,
    host: product.host,
    entry_point: "client/index.html",
  };

  const csxsManifest = `<?xml version="1.0" encoding="UTF-8"?>
<ExtensionManifest Version="7.0" ExtensionBundleId="${product.bundle_id}" ExtensionBundleVersion="${version}" ExtensionBundleName="${product.name}">
  <ExtensionList>
    <Extension Id="${product.bundle_id}.main" Version="${version}" />
  </ExtensionList>
  <ExecutionEnvironment>
    <HostList>
      <Host Name="AEFT" Version="[18.0,99.9]" />
      <Host Name="PPRO" Version="[15.0,99.9]" />
    </HostList>
    <LocaleList><Locale Code="All" /></LocaleList>
    <RequiredRuntimeList>
      <RequiredRuntime Name="CSXS" Version="9.0" />
    </RequiredRuntimeList>
  </ExecutionEnvironment>
  <DispatchInfoList>
    <Extension Id="${product.bundle_id}.main">
      <DispatchInfo>
        <Resources>
          <MainPath>./client/index.html</MainPath>
        </Resources>
      </DispatchInfo>
    </Extension>
  </DispatchInfoList>
</ExtensionManifest>
`;

  const clientHtml = `<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>${product.name} v${version}</title></head>
<body>
  <h1>${product.name}</h1>
  <p>Clean-room independent CEP extension package v${version} (${product.bundle_id}).</p>
</body>
</html>
`;

  const zipBytes = buildZipArchive([
    { name: "manifest.json", data: JSON.stringify(pkgManifest, null, 2) },
    { name: "CSXS/manifest.xml", data: csxsManifest },
    { name: "client/index.html", data: clientHtml },
  ]);
  const sha256 = sha256Hex(zipBytes);
  const sigMessage = `FPM-PKG-V1\n${product.id}\n${version}\n${product.bundle_id}\n${sha256}`;
  const signature_b64 = signP256IeeeP1363(privateKey, sigMessage);
  return { zipBytes, sha256, signature_b64 };
}

function buildCatalogState(privateKey) {
  const products = [
    {
      id: "cep-sample-panel",
      initials: "SP",
      name: "Sample Studio Panel",
      description: "Clean-room CEP panel distribution with ECDSA P-256 package signatures and receipt verification.",
      category: "cep-panel",
      bundle_id: "com.independent.samplepanel",
      install_dir_name: "com.independent.samplepanel",
      host: "After Effects & Premiere Pro",
      latest_version: "1.2.0",
      available: true,
      requires_license: true,
      compatibility: {
        os_targets: ["windows"],
        min_app_version: "0.1.0",
        adobe_hosts: ["After Effects", "Premiere Pro"],
      },
      versions: ["1.0.0", "1.2.0"],
    },
    {
      id: "cep-color-utility",
      initials: "CU",
      name: "Color Utility CEP Extension",
      description: "Independent LUT & color reference panel distributed in clean-room .fpmpkg.zip format.",
      category: "cep-panel",
      bundle_id: "com.independent.colorutility",
      install_dir_name: "com.independent.colorutility",
      host: "Premiere Pro & After Effects",
      latest_version: "2.0.1",
      available: true,
      requires_license: true,
      compatibility: {
        os_targets: ["windows"],
        min_app_version: "0.1.0",
        adobe_hosts: ["Premiere Pro", "After Effects"],
      },
      versions: ["1.9.0", "2.0.1"],
    },
  ];

  const bundles = new Map();
  const detailedProducts = products.map((p) => {
    const versionEntries = p.versions.map((ver, idx) => {
      const built = createSampleCepBundleZip(p, ver, privateKey);
      bundles.set(`${p.id}@${ver}`, built);
      return {
        version: ver,
        released_at: idx === 0 ? "2026-10-01T00:00:00Z" : "2026-12-10T00:00:00Z",
        sha256: built.sha256,
        size_bytes: built.zipBytes.length,
        changelog: idx === 0 ? "Initial clean-room release." : "Maintenance & compatibility update.",
        package_url: `/v1/packages/${p.id}/${ver}`,
        package_signature_b64: built.signature_b64,
      };
    });
    return {
      id: p.id,
      initials: p.initials,
      name: p.name,
      description: p.description,
      category: p.category,
      bundle_id: p.bundle_id,
      install_dir_name: p.install_dir_name,
      host: p.host,
      latest_version: p.latest_version,
      available: p.available,
      requires_license: p.requires_license,
      compatibility: p.compatibility,
      versions: versionEntries,
    };
  });

  return { products: detailedProducts, bundles };
}

function loadOrInitLicenses(licensesDbPath) {
  if (fs.existsSync(licensesDbPath)) {
    return JSON.parse(fs.readFileSync(licensesDbPath, "utf8"));
  }
  const now = Math.floor(Date.now() / 1000);
  const initial = {
    "FLEX-DEMO-1111-2222-3333": {
      product_id: "cep-sample-panel",
      max_devices: 2,
      devices: [],
      revoked: false,
      expires_at_unix: now + 30 * ONE_DAY_SECS,
      lease_ttl_secs: 7 * ONE_DAY_SECS,
    },
    "FLEX-SINGLE-4444-5555-6666": {
      product_id: "cep-color-utility",
      max_devices: 1,
      devices: [],
      revoked: false,
      expires_at_unix: now + 30 * ONE_DAY_SECS,
      lease_ttl_secs: 7 * ONE_DAY_SECS,
    },
    "FLEX-REVOKED-0000-0000-0001": {
      product_id: "cep-sample-panel",
      max_devices: 2,
      devices: [],
      revoked: true,
      expires_at_unix: now + 30 * ONE_DAY_SECS,
      lease_ttl_secs: 7 * ONE_DAY_SECS,
    },
    "FLEX-EXPIRED-0000-0000-0002": {
      product_id: "cep-sample-panel",
      max_devices: 2,
      devices: [],
      revoked: false,
      expires_at_unix: now - 3600,
      lease_ttl_secs: 3600,
    },
  };
  fs.writeFileSync(licensesDbPath, JSON.stringify(initial, null, 2), "utf8");
  return initial;
}

function saveLicenses(licensesDbPath, db) {
  const tmp = `${licensesDbPath}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(db, null, 2), "utf8");
  fs.renameSync(tmp, licensesDbPath);
}

function maskLicenseKey(key) {
  const parts = String(key).trim().toUpperCase().split("-");
  if (parts.length < 3) return "FLEX-****";
  return `${parts[0]}-****-****-${parts[parts.length - 1]}`;
}

export function canonicalLeaseMessage(payload) {
  return [
    "FPM-LEASE-V1",
    String(payload.schema_version),
    payload.lease_id,
    payload.product_id,
    payload.license_key_masked,
    payload.device_binding_hash,
    String(payload.issued_at_unix),
    String(payload.expires_at_unix),
    String(payload.revoked),
    String(payload.max_devices),
    String(payload.active_devices),
  ].join("\n");
}

function sendJson(res, statusCode, bodyObj) {
  const json = JSON.stringify(bodyObj);
  res.writeHead(statusCode, {
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
  });
  res.end(json);
}

function readJsonBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let total = 0;
    req.on("data", (chunk) => {
      total += chunk.length;
      if (total > MAX_JSON_BODY_BYTES) {
        reject(new Error("Request body exceeds maximum size."));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on("end", () => {
      try {
        const raw = Buffer.concat(chunks).toString("utf8");
        resolve(raw.trim() ? JSON.parse(raw) : {});
      } catch {
        reject(new Error("Malformed JSON request body."));
      }
    });
    req.on("error", reject);
  });
}

function parseSemver(v) {
  const clean = String(v || "").trim().replace(/^v/i, "").split("-")[0];
  const parts = clean.split(".").map((n) => Number.parseInt(n, 10));
  if (parts.some((n) => Number.isNaN(n))) return null;
  return [parts[0] ?? 0, parts[1] ?? 0, parts[2] ?? 0];
}

function compareSemver(a, b) {
  const pa = parseSemver(a);
  const pb = parseSemver(b);
  if (!pa || !pb) return a === b ? 0 : 1;
  for (let i = 0; i < 3; i += 1) {
    if (pa[i] !== pb[i]) return pa[i] > pb[i] ? 1 : -1;
  }
  return 0;
}

export function startDevServer({
  port = DEFAULT_PORT,
  runtimeDir = DEFAULT_RUNTIME_DIR,
  writeSessionFile = true,
} = {}) {
  const licensesDbPath = path.join(runtimeDir, "licenses.json");
  const sessionInfoPath = path.join(runtimeDir, "dev-session.json");
  const { privateKey, publicB64 } = ensureRuntimeKeys(runtimeDir);
  const { products, bundles } = buildCatalogState(privateKey);
  const sessionToken = crypto.randomBytes(32).toString("hex");
  const licensesDb = loadOrInitLicenses(licensesDbPath);

  const server = http.createServer(async (req, res) => {
    const addr = server.address();
    const actualPort = typeof addr === "object" && addr ? addr.port : port;
    const expectedHost = `127.0.0.1:${actualPort}`;

    // Strict DNS rebinding & cross-origin browser protection
    const hostHeader = String(req.headers.host || "").trim().toLowerCase();
    if (hostHeader !== expectedHost) {
      return sendJson(res, 403, { error: "Forbidden host header (DNS rebinding blocked)." });
    }
    if (req.headers.origin !== undefined || req.headers.referer !== undefined) {
      return sendJson(res, 403, { error: "Cross-origin browser requests are forbidden." });
    }

    // Per-session bearer authentication
    const authHeader = String(req.headers.authorization || "");
    const expectedAuth = `Bearer ${sessionToken}`;
    const authBuf = Buffer.from(authHeader, "utf8");
    const expectedBuf = Buffer.from(expectedAuth, "utf8");
    if (authBuf.length !== expectedBuf.length || !crypto.timingSafeEqual(authBuf, expectedBuf)) {
      return sendJson(res, 401, { error: "Unauthorized: valid per-session bearer token required." });
    }

    const reqUrl = new URL(req.url || "/", `http://${expectedHost}`);
    const pathname = reqUrl.pathname;

    if (req.method === "GET" && pathname === "/v1/health") {
      return sendJson(res, 200, {
        ok: true,
        api_version: "1.0",
        public_key_spki_b64: publicB64,
        server_time_unix: Math.floor(Date.now() / 1000),
      });
    }

    if (req.method === "GET" && pathname === "/v1/catalog") {
      const synced_at_unix = Math.floor(Date.now() / 1000);
      const catalogBody = {
        schema_version: 1,
        catalog_version: "2026.12.17",
        synced_at_unix,
        products,
      };
      const canonical = JSON.stringify(catalogBody.products);
      const catalog_signature_b64 = signP256IeeeP1363(
        privateKey,
        `FPM-CATALOG-V1\n${catalogBody.catalog_version}\n${synced_at_unix}\n${sha256Hex(Buffer.from(canonical, "utf8"))}`
      );
      return sendJson(res, 200, { ...catalogBody, catalog_signature_b64 });
    }

    if (req.method === "GET" && pathname.startsWith("/v1/catalog/")) {
      const productId = decodeURIComponent(pathname.slice("/v1/catalog/".length));
      const found = products.find((p) => p.id === productId);
      if (!found) {
        return sendJson(res, 404, { error: `Unknown catalog product '${productId}'.` });
      }
      return sendJson(res, 200, found);
    }

    if (req.method === "POST" && pathname === "/v1/catalog/compare") {
      try {
        const body = await readJsonBody(req);
        const installedList = Array.isArray(body.installed) ? body.installed : [];
        const comparisons = products.map((prod) => {
          const item = installedList.find((x) => x && x.product_id === prod.id);
          if (!item || !item.installed_version) {
            return {
              product_id: prod.id,
              latest_version: prod.latest_version,
              installed_version: null,
              status: "not_installed",
            };
          }
          const cmp = compareSemver(prod.latest_version, item.installed_version);
          return {
            product_id: prod.id,
            latest_version: prod.latest_version,
            installed_version: item.installed_version,
            status: cmp > 0 ? "update_available" : cmp === 0 ? "up_to_date" : "ahead_of_catalog",
          };
        });
        return sendJson(res, 200, { comparisons });
      } catch (err) {
        return sendJson(res, 400, { error: err.message });
      }
    }

    if (req.method === "GET" && pathname.startsWith("/v1/packages/")) {
      const parts = pathname.slice("/v1/packages/".length).split("/");
      if (parts.length !== 2) {
        return sendJson(res, 400, { error: "Expected /v1/packages/:productId/:version" });
      }
      const key = `${decodeURIComponent(parts[0])}@${decodeURIComponent(parts[1])}`;
      const pkg = bundles.get(key);
      if (!pkg) {
        return sendJson(res, 404, { error: `Package archive '${key}' not found.` });
      }
      res.writeHead(200, {
        "Content-Type": "application/zip",
        "Content-Length": String(pkg.zipBytes.length),
        "X-Package-Sha256": pkg.sha256,
        "X-Package-Signature-B64": pkg.signature_b64,
        "Cache-Control": "no-store",
      });
      return res.end(pkg.zipBytes);
    }

    if (req.method === "POST" && pathname === "/v1/licenses/activate") {
      try {
        const body = await readJsonBody(req);
        const licenseKey = String(body.license_key || "").trim().toUpperCase();
        const productId = String(body.product_id || "").trim();
        const deviceHash = String(body.device_binding_hash || "").trim().toLowerCase();
        if (!/^[a-f0-9]{64}$/.test(deviceHash)) {
          return sendJson(res, 400, { error: "Valid 64-hex SHA-256 device_binding_hash is required." });
        }
        const record = licensesDb[licenseKey];
        if (!record) {
          return sendJson(res, 404, { error: "License key not recognized." });
        }
        if (record.product_id !== productId) {
          return sendJson(res, 403, { error: "License key is not valid for this product." });
        }
        if (record.revoked) {
          return sendJson(res, 403, { error: "License has been revoked by issuer." });
        }
        const now = Math.floor(Date.now() / 1000);
        if (record.expires_at_unix <= now) {
          return sendJson(res, 403, { error: "License subscription has expired." });
        }
        if (!record.devices.includes(deviceHash)) {
          if (record.devices.length >= record.max_devices) {
            return sendJson(res, 409, {
              error: `Device activation limit reached (${record.devices.length}/${record.max_devices}).`,
            });
          }
          record.devices.push(deviceHash);
          saveLicenses(licensesDbPath, licensesDb);
        }

        const leasePayload = {
          schema_version: 1,
          lease_id: crypto.randomUUID(),
          product_id: productId,
          license_key_masked: maskLicenseKey(licenseKey),
          device_binding_hash: deviceHash,
          issued_at_unix: now,
          expires_at_unix: Math.min(now + record.lease_ttl_secs, record.expires_at_unix),
          revoked: false,
          max_devices: record.max_devices,
          active_devices: record.devices.length,
          signature_alg: "ECDSA-P256-SHA256",
        };
        const signature_b64 = signP256IeeeP1363(privateKey, canonicalLeaseMessage(leasePayload));
        return sendJson(res, 200, { ...leasePayload, signature_b64 });
      } catch (err) {
        return sendJson(res, 400, { error: err.message });
      }
    }

    if (req.method === "POST" && pathname === "/v1/licenses/refresh") {
      try {
        const body = await readJsonBody(req);
        const licenseKey = String(body.license_key || "").trim().toUpperCase();
        const productId = String(body.product_id || "").trim();
        const deviceHash = String(body.device_binding_hash || "").trim().toLowerCase();
        if (!/^[a-f0-9]{64}$/.test(deviceHash)) {
          return sendJson(res, 400, { error: "Valid device_binding_hash required." });
        }
        const record = licensesDb[licenseKey];
        if (!record || record.product_id !== productId) {
          return sendJson(res, 404, { error: "License record not found." });
        }
        if (record.revoked) {
          return sendJson(res, 403, { error: "License revoked." });
        }
        const now = Math.floor(Date.now() / 1000);
        if (record.expires_at_unix <= now) {
          return sendJson(res, 403, { error: "License expired." });
        }
        if (!record.devices.includes(deviceHash)) {
          return sendJson(res, 403, { error: "Device is not activated under this license." });
        }
        const leasePayload = {
          schema_version: 1,
          lease_id: String(body.lease_id || crypto.randomUUID()),
          product_id: productId,
          license_key_masked: maskLicenseKey(licenseKey),
          device_binding_hash: deviceHash,
          issued_at_unix: now,
          expires_at_unix: Math.min(now + record.lease_ttl_secs, record.expires_at_unix),
          revoked: false,
          max_devices: record.max_devices,
          active_devices: record.devices.length,
          signature_alg: "ECDSA-P256-SHA256",
        };
        const signature_b64 = signP256IeeeP1363(privateKey, canonicalLeaseMessage(leasePayload));
        return sendJson(res, 200, { ...leasePayload, signature_b64 });
      } catch (err) {
        return sendJson(res, 400, { error: err.message });
      }
    }

    if (req.method === "POST" && pathname === "/v1/licenses/deactivate") {
      try {
        const body = await readJsonBody(req);
        const licenseKey = String(body.license_key || "").trim().toUpperCase();
        const deviceHash = String(body.device_binding_hash || "").trim().toLowerCase();
        const record = licensesDb[licenseKey];
        if (!record) {
          return sendJson(res, 404, { error: "License record not found." });
        }
        record.devices = record.devices.filter((d) => d !== deviceHash);
        saveLicenses(licensesDbPath, licensesDb);
        return sendJson(res, 200, {
          deactivated: true,
          active_devices: record.devices.length,
          max_devices: record.max_devices,
        });
      } catch (err) {
        return sendJson(res, 400, { error: err.message });
      }
    }

    return sendJson(res, 404, { error: "Endpoint not found." });
  });

  return new Promise((resolve) => {
    server.listen(port, "127.0.0.1", () => {
      const addr = server.address();
      const boundPort = typeof addr === "object" && addr ? addr.port : port;
      const baseUrl = `http://127.0.0.1:${boundPort}`;
      if (writeSessionFile) {
        fs.writeFileSync(
          sessionInfoPath,
          JSON.stringify(
            {
              base_url: baseUrl,
              session_token: sessionToken,
              public_key_spki_b64: publicB64,
              pid: process.pid,
              started_at: new Date().toISOString(),
            },
            null,
            2
          ),
          { encoding: "utf8", mode: 0o600 }
        );
      }
      resolve({ server, port: boundPort, baseUrl, sessionToken, publicB64, licensesDb, sessionInfoPath });
    });
  });
}

if (process.argv[1] && path.resolve(process.argv[1]) === __filename) {
  const { baseUrl, sessionToken, publicB64, sessionInfoPath } = await startDevServer();
  console.log(`Flex PM clean-room dev API listening on ${baseUrl} (127.0.0.1 only)`);
  console.log(`Session info written to ${sessionInfoPath}`);
  console.log(`Public key SPKI base64: ${publicB64}`);
  console.log(`Session token length: ${sessionToken.length} hex chars`);
}
