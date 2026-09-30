import { useEffect, useId, useRef, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode } from "react";

export type ButtonVariant = "primary" | "secondary" | "quiet" | "danger";

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: ButtonVariant;
  size?: "sm" | "md" | "lg";
  loading?: boolean;
};

export function Button({ variant = "primary", size = "md", loading = false, disabled, children, ...props }: ButtonProps) {
  return (
    <button className={`button button-${variant} button-${size}`} disabled={disabled || loading} {...props}>
      {loading ? <span className="button-spinner" aria-hidden="true" /> : null}
      <span>{children}</span>
    </button>
  );
}

export function Card({ children, className = "", ...props }: { children: ReactNode; className?: string } & React.HTMLAttributes<HTMLElement>) {
  return <section className={`card ${className}`.trim()} {...props}>{children}</section>;
}

export function StatusBadge({ tone, children }: { tone: "success" | "warning" | "danger" | "neutral"; children: ReactNode }) {
  return <span className={`status-badge status-badge-${tone}`} role="status">{children}</span>;
}

type TextFieldProps = InputHTMLAttributes<HTMLInputElement> & {
  label: string;
  hint?: string;
  error?: string;
};

export function TextField({ label, hint, error, id, className = "", ...props }: TextFieldProps) {
  const generatedId = useId();
  const fieldId = id ?? generatedId;
  const hintId = hint ? `${fieldId}-hint` : undefined;
  const errorId = error ? `${fieldId}-error` : undefined;
  const describedBy = [hintId, errorId, props["aria-describedby"]].filter(Boolean).join(" ") || undefined;

  return (
    <div className="field">
      <label htmlFor={fieldId}>{label}</label>
      <input id={fieldId} className={`text-input ${error ? "text-input-error" : ""} ${className}`.trim()} aria-invalid={error ? "true" : undefined} aria-describedby={describedBy} {...props} />
      {hint ? <p className="field-hint" id={hintId}>{hint}</p> : null}
      {error ? <p className="field-error" id={errorId} role="alert">{error}</p> : null}
    </div>
  );
}

export function SegmentedControl<T extends string>({ label, options, value, onChange }: { label: string; options: Array<{ value: T; label: string; description?: string }>; value: T; onChange: (value: T) => void }) {
  const groupId = useId();
  return (
    <fieldset className="segmented-fieldset">
      <legend>{label}</legend>
      <div className="segmented-control" role="radiogroup" aria-labelledby={groupId}>
        <span id={groupId} className="sr-only">{label}</span>
        {options.map((option) => (
          <label className={`segment ${option.value === value ? "segment-selected" : ""}`} key={option.value}>
            <input type="radio" name={groupId} value={option.value} checked={option.value === value} onChange={() => onChange(option.value)} />
            <span>
              <strong>{option.label}</strong>
              {option.description ? <small>{option.description}</small> : null}
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

export function EmptyState({ icon = "✦", title, description, action }: { icon?: string; title: string; description: string; action?: ReactNode }) {
  return (
    <div className="empty-state" role="status">
      <div className="empty-icon" aria-hidden="true">{icon}</div>
      <h2>{title}</h2>
      <p>{description}</p>
      {action ? <div className="empty-action">{action}</div> : null}
    </div>
  );
}

export function LoadingState({ label = "正在加载" }: { label?: string }) {
  return <div className="loading-state" role="status" aria-live="polite"><span className="loading-spinner" aria-hidden="true" /><span>{label}</span></div>;
}

export function ErrorState({ title = "暂时无法加载", description, action }: { title?: string; description: string; action?: ReactNode }) {
  return (
    <div className="error-state" role="alert">
      <span className="error-icon" aria-hidden="true">!</span>
      <div>
        <h3>{title}</h3>
        <p>{description}</p>
        {action ? <div className="error-action">{action}</div> : null}
      </div>
    </div>
  );
}

export function Tooltip({ label, children }: { label: string; children: ReactNode }) {
  const tooltipId = useId();
  const triggerRef = useRef<HTMLButtonElement>(null);
  return (
    <span className="tooltip">
      <button ref={triggerRef} className="tooltip-trigger" type="button" aria-label={label} aria-describedby={tooltipId}>{children}</button>
      <span className="tooltip-content" id={tooltipId} role="tooltip">{label}</span>
    </span>
  );
}

export function Modal({ open, title, description, onClose, children, footer }: { open: boolean; title: string; description?: string; onClose: () => void; children: ReactNode; footer?: ReactNode }) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => { if (event.key === "Escape") onClose(); };
    document.addEventListener("keydown", onKeyDown);
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.body.style.overflow = previousOverflow;
    };
  }, [onClose, open]);

  if (!open) return null;
  return (
    <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}>
      <section className="modal" role="dialog" aria-modal="true" aria-labelledby="modal-title" aria-describedby={description ? "modal-description" : undefined}>
        <div className="modal-header">
          <div><h2 id="modal-title">{title}</h2>{description ? <p id="modal-description">{description}</p> : null}</div>
          <button className="icon-button" type="button" aria-label="关闭弹窗" onClick={onClose}>×</button>
        </div>
        <div className="modal-body">{children}</div>
        {footer ? <div className="modal-footer">{footer}</div> : null}
      </section>
    </div>
  );
}

export function VisuallyHidden({ children }: { children: ReactNode }) {
  return <span className="sr-only">{children}</span>;
}
