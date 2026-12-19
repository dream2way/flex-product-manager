import React, { useState } from "react";
import { TagBadge } from "../components/StatusPill";

interface LoginPreviewScreenProps {
  appVersion: string;
  onContinueMock: () => void;
  onShowAuthStub: (title: string, detail: string) => void;
}

export const LoginPreviewScreen: React.FC<LoginPreviewScreenProps> = ({
  appVersion,
  onContinueMock,
  onShowAuthStub,
}) => {
  const [email, setEmail] = useState("");
  const [otpStep, setOtpStep] = useState(false);
  const [otpCode, setOtpCode] = useState("");

  return (
    <div className="login-view">
      <div className="auth-card">
        <div className="auth-brand">
          <div className="brand-mark">F</div>
          <b>Flex Product Manager</b>
          <span className="ver-pill">v{appVersion}</span>
        </div>

        <h1>Sign in to your account</h1>
        <p className="sub" style={{ marginBottom: 18 }}>
          Login Gate UI preview <TagBadge tone="evidence">Phase 3 Auth</TagBadge>
        </p>

        <button
          type="button"
          className="btn-google"
          onClick={() =>
            onShowAuthStub(
              "Google Sign-In",
              "Google OAuth loopback authentication is disabled in Phase 2."
            )
          }
        >
          <span>Continue with Google (Disabled in Phase 2)</span>
        </button>

        <div className="auth-div">or sign in with email</div>

        {!otpStep ? (
          <>
            <div className="field">
              <label htmlFor="preview-email">Email address</label>
              <input
                id="preview-email"
                type="email"
                placeholder="you@example.com"
                value={email}
                onChange={(e) => setEmail(e.target.value)}
              />
            </div>
            <button
              type="button"
              className="primary"
              style={{ width: "100%", height: 38 }}
              onClick={() => setOtpStep(true)}
            >
              Send verification code (UI preview)
            </button>
          </>
        ) : (
          <>
            <div className="field">
              <label htmlFor="preview-otp">
                6-digit code for {email || "you@example.com"}
              </label>
              <input
                id="preview-otp"
                type="text"
                maxLength={6}
                placeholder="000000"
                value={otpCode}
                onChange={(e) => setOtpCode(e.target.value)}
              />
            </div>
            <button
              type="button"
              className="primary"
              style={{ width: "100%", height: 38 }}
              onClick={() =>
                onShowAuthStub(
                  "Email OTP Verification",
                  "Email OTP verification is disabled in Phase 2."
                )
              }
            >
              Verify and sign in
            </button>
            <div style={{ marginTop: 10 }}>
              <button
                type="button"
                className="link-btn"
                onClick={() => setOtpStep(false)}
              >
                Change email
              </button>
            </div>
          </>
        )}

        <div
          style={{
            marginTop: 18,
            paddingTop: 14,
            borderTop: "1px solid var(--line)",
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
          }}
        >
          <span className="hint">No real auth in Phase 2</span>
          <button type="button" className="sm" onClick={onContinueMock}>
            Return to Mock Workspace
          </button>
        </div>
      </div>
    </div>
  );
};
