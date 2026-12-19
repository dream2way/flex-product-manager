import React, { useEffect, useId } from "react";

interface ToastProps {
  message: string | null;
  isError?: boolean;
}

export const Toast: React.FC<ToastProps> = ({ message, isError = false }) => {
  if (!message) return null;
  return (
    <div className={`toast${isError ? " bad" : ""}`} role="status">
      {message}
    </div>
  );
};

interface ModalProps {
  open: boolean;
  title: string;
  body: React.ReactNode;
  confirmLabel?: string;
  onConfirm?: () => void;
  onClose: () => void;
}

export const Modal: React.FC<ModalProps> = ({
  open,
  title,
  body,
  confirmLabel,
  onConfirm,
  onClose,
}) => {
  const headingId = useId();

  useEffect(() => {
    if (!open) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [open, onClose]);

  if (!open) return null;
  return (
    <div className="veil" role="dialog" aria-modal="true" aria-labelledby={headingId} onClick={onClose}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <h3 id={headingId}>{title}</h3>
        <div className="sub">{body}</div>
        <div className="btns">
          <button type="button" onClick={onClose}>
            Close
          </button>
          {confirmLabel && onConfirm && (
            <button type="button" className="primary" onClick={onConfirm}>
              {confirmLabel}
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
