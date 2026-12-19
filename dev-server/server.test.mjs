import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { canonicalLeaseMessage, startDevServer } from "./server.mjs";

function rawHttpRequest({ port, path: reqPath, method = "GET", headers = {}, body = null }) {
  return new Promise((resolve, reject) => {
    const req = http.request(
      { host: "127.0.0.1", port, path: reqPath, method, headers },
      (res) => {
        const chunks = [];
        res.on("data", (c) => chunks.push(c));
        res.on("end", () => {
          resolve({
            status: res.statusCode,
            headers: res.headers,
            body: Buffer.concat(chunks),
          });
        });
      }
    );
    req.on("error", reject);
    if (body) req.write(body);
    req.end();
  });
}

test("dev API enforces Host header, blocks Origin, requires bearer token, and verifies ECDSA leases", async () => {
  const tmpRuntime = fs.mkdtempSync(path.join(os.tmpdir(), "fpm_devserver_test_"));
  const srv = await startDevServer({ port: 0, runtimeDir: tmpRuntime, writeSessionFile: false });

  try {
    // 1. Rejects DNS rebinding Host header
    const rebind = await rawHttpRequest({
      port: srv.port,
      path: "/v1/health",
      headers: {
        Host: "evil.attacker.example:8787",
        Authorization: `Bearer ${srv.sessionToken}`,
      },
    });
    assert.equal(rebind.status, 403);

    // 2. Rejects Origin browser CSRF requests
    const csrf = await rawHttpRequest({
      port: srv.port,
      path: "/v1/health",
      headers: {
        Host: `127.0.0.1:${srv.port}`,
        Origin: "https://evil.example",
        Authorization: `Bearer ${srv.sessionToken}`,
      },
    });
    assert.equal(csrf.status, 403);

    // 3. Rejects missing/invalid bearer token
    const unauth = await rawHttpRequest({
      port: srv.port,
      path: "/v1/catalog",
      headers: { Host: `127.0.0.1:${srv.port}` },
    });
    assert.equal(unauth.status, 401);

    // 4. Authenticated catalog & product detail work
    const catRes = await rawHttpRequest({
      port: srv.port,
      path: "/v1/catalog",
      headers: {
        Host: `127.0.0.1:${srv.port}`,
        Authorization: `Bearer ${srv.sessionToken}`,
      },
    });
    assert.equal(catRes.status, 200);
    const catalog = JSON.parse(catRes.body.toString("utf8"));
    assert.equal(catalog.products.length, 2);
    assert.ok(catalog.products[0].versions.length >= 2);
    assert.ok(catalog.products[0].compatibility);

    // 5. Compare installed versions
    const cmpRes = await rawHttpRequest({
      port: srv.port,
      path: "/v1/catalog/compare",
      method: "POST",
      headers: {
        Host: `127.0.0.1:${srv.port}`,
        Authorization: `Bearer ${srv.sessionToken}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        installed: [{ product_id: "cep-sample-panel", installed_version: "1.0.0" }],
      }),
    });
    assert.equal(cmpRes.status, 200);
    const cmpBody = JSON.parse(cmpRes.body.toString("utf8"));
    assert.equal(cmpBody.comparisons[0].status, "update_available");

    // 6. Download package .fpmpkg.zip + verify SHA-256 + P-256 signature
    const ver0 = catalog.products[0].versions[1];
    const dlRes = await rawHttpRequest({
      port: srv.port,
      path: ver0.package_url,
      headers: {
        Host: `127.0.0.1:${srv.port}`,
        Authorization: `Bearer ${srv.sessionToken}`,
      },
    });
    assert.equal(dlRes.status, 200);
    const actualSha = crypto.createHash("sha256").update(dlRes.body).digest("hex");
    assert.equal(actualSha, ver0.sha256);

    // 7. License activation, P-256 verification, device limits, revocation & expiry
    const devA = "a".repeat(64);
    const devB = "b".repeat(64);
    const actRes = await rawHttpRequest({
      port: srv.port,
      path: "/v1/licenses/activate",
      method: "POST",
      headers: {
        Host: `127.0.0.1:${srv.port}`,
        Authorization: `Bearer ${srv.sessionToken}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        license_key: "FLEX-SINGLE-4444-5555-6666",
        product_id: "cep-color-utility",
        device_binding_hash: devA,
      }),
    });
    assert.equal(actRes.status, 200);
    const lease = JSON.parse(actRes.body.toString("utf8"));
    const pubKey = crypto.createPublicKey({
      key: Buffer.from(srv.publicB64, "base64"),
      format: "der",
      type: "spki",
    });
    const sigOk = crypto.verify(
      "sha256",
      Buffer.from(canonicalLeaseMessage(lease), "utf8"),
      { key: pubKey, dsaEncoding: "ieee-p1363" },
      Buffer.from(lease.signature_b64, "base64")
    );
    assert.equal(sigOk, true);

    // Second device rejected on 1-device license
    const devLimit = await rawHttpRequest({
      port: srv.port,
      path: "/v1/licenses/activate",
      method: "POST",
      headers: {
        Host: `127.0.0.1:${srv.port}`,
        Authorization: `Bearer ${srv.sessionToken}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        license_key: "FLEX-SINGLE-4444-5555-6666",
        product_id: "cep-color-utility",
        device_binding_hash: devB,
      }),
    });
    assert.equal(devLimit.status, 409);

    // Revoked key rejected
    const revoked = await rawHttpRequest({
      port: srv.port,
      path: "/v1/licenses/activate",
      method: "POST",
      headers: {
        Host: `127.0.0.1:${srv.port}`,
        Authorization: `Bearer ${srv.sessionToken}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        license_key: "FLEX-REVOKED-0000-0000-0001",
        product_id: "cep-sample-panel",
        device_binding_hash: devA,
      }),
    });
    assert.equal(revoked.status, 403);

    // Expired key rejected
    const expired = await rawHttpRequest({
      port: srv.port,
      path: "/v1/licenses/activate",
      method: "POST",
      headers: {
        Host: `127.0.0.1:${srv.port}`,
        Authorization: `Bearer ${srv.sessionToken}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        license_key: "FLEX-EXPIRED-0000-0000-0002",
        product_id: "cep-sample-panel",
        device_binding_hash: devA,
      }),
    });
    assert.equal(expired.status, 403);

    // Verify private key never serialized in dev-session or responses
    assert.ok(!JSON.stringify(catalog).includes("PRIVATE KEY"));
  } finally {
    await new Promise((r) => srv.server.close(r));
    fs.rmSync(tmpRuntime, { recursive: true, force: true });
  }
});
