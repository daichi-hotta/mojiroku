// 共有 UI プリミティブ（ダーク Studio）。全ビューはここを組み合わせて作る。
import {
  Fragment,
  useEffect,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import { CheckIcon, ChevronDownIcon, MoreIcon, XIcon } from "./icons";

// ── Button ──────────────────────────────────────────────────────────────
type ButtonVariant = "primary" | "secondary" | "ghost" | "danger" | "destructive";
type ButtonSize = "sm" | "md";

const BTN_SIZE: Record<ButtonSize, string> = {
  sm: "h-8 px-3 text-[13px] gap-1.5",
  md: "h-10 px-4 text-[13px] gap-2",
};

const BTN_VARIANT: Record<ButtonVariant, string> = {
  primary: "bg-brand-gradient text-on-brand hover:brightness-110",
  secondary: "bg-surface-2 border border-border-2 text-ink hover:bg-hover",
  ghost: "text-sub hover:bg-hover hover:text-ink",
  danger: "text-red-light hover:bg-red/12",
  destructive: "border border-danger text-danger hover:bg-danger-subtle",
};

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  icon?: ReactNode;
}

export function Button({
  variant = "secondary",
  size = "md",
  icon,
  className,
  children,
  style,
  ...rest
}: ButtonProps) {
  return (
    <button
      {...rest}
      style={style}
      className={cx(
        "inline-flex items-center justify-center rounded-btn font-medium transition-colors",
        "disabled:cursor-not-allowed disabled:opacity-45",
        BTN_SIZE[size],
        BTN_VARIANT[variant],
        className,
      )}
    >
      {icon}
      {children}
    </button>
  );
}

export interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
}

export function IconButton({ label, title, className, children, ...rest }: IconButtonProps) {
  return (
    <button
      {...rest}
      aria-label={label}
      title={title ?? label}
      className={cx(
        "inline-flex h-8 w-8 items-center justify-center rounded-btn text-sub",
        "transition-colors hover:bg-hover hover:text-ink disabled:opacity-45",
        className,
      )}
    >
      {children}
    </button>
  );
}

// ── Badge ───────────────────────────────────────────────────────────────
type Tone = "indigo" | "green" | "cyan" | "amber" | "red" | "neutral" | "purple";

const BADGE_TONE: Record<Tone, string> = {
  indigo: "text-brand-lighter bg-brand/14",
  green: "text-green bg-green/13",
  cyan: "text-cyan bg-cyan/13",
  amber: "text-amber bg-amber/14",
  red: "text-red-light bg-red/13",
  purple: "text-purple bg-purple/14",
  neutral: "text-sub bg-hover",
};

export function Badge({
  tone = "neutral",
  className,
  children,
}: {
  tone?: Tone;
  className?: string;
  children: ReactNode;
}) {
  return (
    <span
      className={cx(
        "inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[11px] font-medium",
        BADGE_TONE[tone],
        className,
      )}
    >
      {children}
    </span>
  );
}

// ── StatusBadge（設定・連携の状態表示。枠付きの小バッジ） ──────────────────
type StatusBadgeTone = "green" | "amber" | "neutral";

const STATUS_BADGE_TONE: Record<StatusBadgeTone, string> = {
  green: "border-green/25 bg-green/10 text-green",
  amber: "border-amber/25 bg-amber/10 text-amber",
  neutral: "border-border-2 bg-surface-2 text-sub",
};

export function StatusBadge({
  tone,
  children,
}: {
  tone: StatusBadgeTone;
  children: ReactNode;
}) {
  return (
    <span
      className={cx(
        "rounded-md border px-1.5 py-0.5 text-[11px]",
        STATUS_BADGE_TONE[tone],
      )}
    >
      {children}
    </span>
  );
}

// ── Chip（選択可能なフィルタ等） ─────────────────────────────────────────
export function Chip({
  active = false,
  onClick,
  className,
  children,
}: {
  active?: boolean;
  onClick?: () => void;
  className?: string;
  children: ReactNode;
}) {
  return (
    <button
      onClick={onClick}
      className={cx(
        "rounded-full border px-3 py-1 text-[13px] transition-colors",
        active
          ? "border-brand/60 bg-brand/16 text-brand-lighter"
          : "border-border-2 text-sub hover:bg-hover hover:text-body",
        className,
      )}
    >
      {children}
    </button>
  );
}

// ── Toggle（スイッチ） ───────────────────────────────────────────────────
export function Toggle({
  checked,
  onChange,
  disabled,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  label?: string;
}) {
  return (
    <button
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cx(
        "relative h-6 w-11 shrink-0 rounded-full transition-colors disabled:opacity-50",
        checked ? "bg-brand" : "bg-border-3",
      )}
    >
      <span
        className={cx(
          "absolute top-0.5 h-5 w-5 rounded-full bg-white shadow transition-all",
          checked ? "left-[22px]" : "left-0.5",
        )}
      />
    </button>
  );
}

// ── Card / Panel ─────────────────────────────────────────────────────────
export function Card({
  className,
  children,
}: {
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className={cx("rounded-card border border-border bg-surface-2", className)}>
      {children}
    </div>
  );
}

// ── Radio ────────────────────────────────────────────────────────────────
export function Radio({
  checked,
  onChange,
  title,
  desc,
  className,
}: {
  checked: boolean;
  onChange: () => void;
  title: ReactNode;
  desc?: ReactNode;
  className?: string;
}) {
  return (
    <button
      onClick={onChange}
      className={cx(
        "flex w-full items-start gap-3 rounded-card border px-4 py-3 text-left transition-colors",
        checked
          ? "border-brand/60 bg-selected"
          : "border-border-2 bg-surface-2 hover:bg-hover",
        className,
      )}
    >
      <span
        className={cx(
          "mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-full border",
          checked ? "border-brand" : "border-border-3",
        )}
      >
        {checked && <span className="h-2 w-2 rounded-full bg-brand" />}
      </span>
      <span className="min-w-0">
        <span className="block text-[13px] font-medium text-ink">{title}</span>
        {desc && <span className="mt-0.5 block text-[12px] text-muted">{desc}</span>}
      </span>
    </button>
  );
}

// ── ProgressBar ──────────────────────────────────────────────────────────
export function ProgressBar({
  value,
  tone = "indigo",
  className,
}: {
  value: number; // 0..1
  tone?: "indigo" | "green";
  className?: string;
}) {
  const pct = Math.max(0, Math.min(1, value)) * 100;
  return (
    <div className={cx("h-1.5 w-full overflow-hidden rounded-full bg-hover", className)}>
      <div
        className={cx(
          "h-full rounded-full transition-all",
          tone === "green" ? "bg-green" : "bg-brand",
        )}
        style={{ width: `${pct}%` }}
      />
    </div>
  );
}

// ── Spinner ──────────────────────────────────────────────────────────────
export function Spinner({ size = 18, className }: { size?: number; className?: string }) {
  return (
    <span
      className={cx("inline-block animate-mjspin rounded-full", className)}
      style={{
        width: size,
        height: size,
        border: "2px solid var(--color-border-3)",
        borderTopColor: "var(--color-brand-light)",
      }}
    />
  );
}

// ── Kbd ──────────────────────────────────────────────────────────────────
export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="rounded border border-border-3 bg-surface px-1.5 py-0.5 font-mono text-[11px] text-sub">
      {children}
    </kbd>
  );
}

// ── SectionLabel ─────────────────────────────────────────────────────────
export function SectionLabel({ children }: { children: ReactNode }) {
  return (
    <div className="text-[11px] font-medium uppercase tracking-[0.08em] text-dim">
      {children}
    </div>
  );
}

// ── Modal（中央・backdrop blur） ─────────────────────────────────────────
export function Modal({
  open,
  onClose,
  children,
  width = 452,
}: {
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  width?: number;
}) {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;
  return createPortal(
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        className="animate-mjfade w-full rounded-win border border-border-3 bg-surface shadow-modal"
        style={{ maxWidth: width }}
        onClick={(e) => e.stopPropagation()}
      >
        {children}
      </div>
    </div>,
    document.body,
  );
}

export function ModalHeader({
  title,
  onClose,
}: {
  title: ReactNode;
  onClose: () => void;
}) {
  const { t } = useI18n();
  return (
    <div className="flex items-center justify-between border-b border-border px-5 py-3.5">
      <h3 className="text-[15px] font-bold text-ink">{title}</h3>
      <IconButton label={t.common.close} onClick={onClose}>
        <XIcon size={16} />
      </IconButton>
    </div>
  );
}

// ── ConfirmDialog（取り消し不可な操作の確認） ───────────────────────────────
// 削除など一度きりの操作の前に一段挟む。busy 中は backdrop/Esc で閉じない。
export function ConfirmDialog({
  open,
  title,
  body,
  confirmLabel,
  cancelLabel,
  busy = false,
  tone = "danger",
  onConfirm,
  onCancel,
}: {
  open: boolean;
  title: ReactNode;
  body?: ReactNode;
  confirmLabel?: string;
  cancelLabel?: string;
  busy?: boolean;
  /** 確定ボタンの色。取り消せない操作は danger（既定）、それ以外は primary。 */
  tone?: "danger" | "primary";
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  // 既定文言は描画時に辞書から引く（destructuring 既定値ではフックを参照できない）。
  const confirmText = confirmLabel ?? t.ui.confirmDelete;
  const cancelText = cancelLabel ?? t.common.cancel;
  return (
    <Modal open={open} onClose={busy ? () => {} : onCancel} width={400}>
      <div className="px-5 py-5">
        <h3 className="text-[15px] font-bold text-ink">{title}</h3>
        {body && <p className="mt-2 text-[13px] leading-relaxed text-muted">{body}</p>}
        <div className="mt-5 flex justify-end gap-2">
          <Button variant="secondary" size="sm" onClick={onCancel} disabled={busy}>
            {cancelText}
          </Button>
          <button
            onClick={onConfirm}
            disabled={busy}
            className={cx(
              "inline-flex h-8 items-center justify-center gap-1.5 rounded-btn px-3.5 text-[13px] font-semibold",
              tone === "danger" ? "border border-danger text-danger hover:bg-danger-subtle" : "bg-brand text-on-brand",
              "transition-[filter] hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-60",
            )}
          >
            {busy && <Spinner size={13} />}
            {confirmText}
          </button>
        </div>
      </div>
    </Modal>
  );
}

// ── Drawer（右からスライド） ─────────────────────────────────────────────
export function Drawer({
  open,
  onClose,
  children,
  width = 420,
}: {
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  width?: number;
}) {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;
  return createPortal(
    <div className="fixed inset-0 z-50 flex justify-end bg-scrim" onClick={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        className="animate-mjdrawer flex h-full flex-col border-l border-border-3 bg-surface shadow-modal"
        style={{ width }}
        onClick={(e) => e.stopPropagation()}
      >
        {children}
      </div>
    </div>,
    document.body,
  );
}

// ── Popover（トリガーにアンカーするメニュー） ──────────────────────────────
export function Popover({
  trigger,
  children,
  align = "right",
  width = 312,
}: {
  /** 開閉状態を受け取って描画するトリガー。 */
  trigger: (args: { open: boolean; toggle: () => void }) => ReactNode;
  children: ReactNode | ((close: () => void) => ReactNode);
  align?: "left" | "right";
  width?: number;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const close = () => setOpen(false);
  return (
    <div ref={ref} className="relative inline-flex">
      {trigger({ open, toggle: () => setOpen((v) => !v) })}
      {open && (
        <div
          className={cx(
            "animate-mjfade absolute top-full z-40 mt-2 rounded-card border border-border-3 bg-popover p-1.5 shadow-pop",
            align === "right" ? "right-0" : "left-0",
          )}
          style={{ width }}
        >
          {typeof children === "function" ? children(close) : children}
        </div>
      )}
    </div>
  );
}

/** Popover 内の 1 行アクション。 */
export function MenuItem({
  icon,
  children,
  onClick,
  hint,
}: {
  icon?: ReactNode;
  children: ReactNode;
  onClick?: () => void;
  hint?: ReactNode;
}) {
  return (
    <button
      onClick={onClick}
      className="flex w-full items-center gap-2.5 rounded-ctl px-2.5 py-2 text-left text-[13px] text-body transition-colors hover:bg-popover-2"
    >
      {icon && <span className="text-sub">{icon}</span>}
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {hint && <span className="text-muted">{hint}</span>}
    </button>
  );
}

export function DropdownCaret() {
  return <ChevronDownIcon size={15} className="text-sub" />;
}

// ── その他（…）メニュー ───────────────────────────────────────────────────
export interface MoreMenuItem {
  label: string;
  /** React の key。既定は label。同じ名前が並びうるときに渡す（Issue #324）。 */
  key?: string;
  icon?: ReactNode;
  onSelect: () => void;
  /** 赤字（削除など）。前に区切り線を入れる。 */
  danger?: boolean;
  disabled?: boolean;
  /** ツールチップ（押せない理由など）。 */
  title?: string;
  /** オン/オフの項目（「音声だけ保存」など）。指定すると右に小さなスイッチを出し、menuitemcheckbox になる。 */
  checked?: boolean;
  /** 1 つだけ選ぶ項目（翻訳の言語など）。指定すると選んだものに印を出し、menuitemradio になる（Issue #390）。 */
  selected?: boolean;
}

/**
 * 「…」ボタンと、押すと開くメニュー（2026-12 の UI 見直しで、行や画面の操作をここにまとめた）。
 * 外を押す・Esc で閉じる。行全体がクリックできる場所に置いても、押したことが行へ伝わらない。
 */
export function MoreMenu({
  items,
  label,
  width = 180,
  className,
  bordered,
  children,
  disabled,
}: {
  items: MoreMenuItem[];
  /** 「…」の代わりにボタンへ出す文字（「テンプレートから作成」など。Issue #324）。 */
  children?: ReactNode;
  disabled?: boolean;
  /** 隣の「共有」などと並べるときの枠つきの形（32px）。 */
  bordered?: boolean;
  /** ボタンの読み上げ名。既定は「その他」。 */
  label?: string;
  width?: number;
  className?: string;
}) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);
  const name = label ?? t.ui.more;
  return (
    <span ref={ref} className={cx("relative inline-flex", className)} onClick={(e) => e.stopPropagation()}>
      <button
        type="button"
        aria-label={name}
        title={name}
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={disabled}
        onClick={() => setOpen((o) => !o)}
        className={cx(
          "flex items-center justify-center transition-colors disabled:opacity-50",
          children
            ? "h-9 gap-1.5 rounded-ctl border border-border-3 px-4 text-[13px] font-medium text-body hover:bg-hover"
            : bordered
              ? "h-8 w-8 rounded-ctl border border-border-3 bg-surface-2"
              : "h-7 w-7 rounded-btn",
          !children && (open ? "bg-hover text-ink" : "text-dim hover:bg-surface-2 hover:text-body"),
        )}
      >
        {children ?? <MoreIcon size={16} />}
      </button>
      {open && (
        <div
          role="menu"
          style={{ width }}
          // 長い一覧（自分のテンプレートは 50 件まで）は 320px でスクロールさせ、窓からはみ出さない（Issue #329）。
          className="absolute right-0 top-[34px] z-30 max-h-[320px] overflow-y-auto rounded-card border border-border-3 bg-popover p-1.5 shadow-pop"
        >
          {items.map((it, i) => (
            <Fragment key={it.key ?? it.label}>
              {it.danger && i > 0 && <div className="mx-1 my-[5px] h-px bg-border-3" />}
              <button
                type="button"
                role={it.selected !== undefined ? "menuitemradio" : it.checked === undefined ? "menuitem" : "menuitemcheckbox"}
                aria-checked={it.selected ?? it.checked}
                disabled={it.disabled}
                title={it.title}
                onClick={() => {
                  setOpen(false);
                  it.onSelect();
                }}
                className={cx(
                  "flex w-full items-center gap-[9px] rounded-ctl px-2.5 py-2 text-left text-[13px] transition-colors hover:bg-hover disabled:opacity-45",
                  it.danger ? "text-red-light" : "text-ink",
                )}
              >
                {it.icon}
                {it.label}
                {it.selected && <CheckIcon size={14} className="ml-auto shrink-0 text-brand" />}
                {it.checked !== undefined && (
                  <span
                    aria-hidden="true"
                    className={cx(
                      "relative ml-auto h-4 w-7 shrink-0 rounded-full transition-colors",
                      it.checked ? "bg-brand" : "bg-border-3",
                    )}
                  >
                    <span
                      className={cx(
                        "absolute top-0.5 h-3 w-3 rounded-full bg-white shadow transition-all",
                        it.checked ? "left-[14px]" : "left-0.5",
                      )}
                    />
                  </span>
                )}
              </button>
            </Fragment>
          ))}
        </div>
      )}
    </span>
  );
}

// ── TodoCheck ───────────────────────────────────────────────────────────
/** やること 1 件のチェックボックスと本文。本文ごと押せる。議事録とホームで共有（Issue #336 / #343）。 */
export function TodoCheck({
  text,
  done,
  disabled,
  onChange,
}: {
  text: string;
  done: boolean;
  disabled: boolean;
  onChange: (done: boolean) => void;
}) {
  return (
    <label className="flex min-w-0 flex-1 cursor-pointer items-start gap-2.5">
      <span className="relative mt-[5px] flex h-3.5 w-3.5 shrink-0">
        <input
          type="checkbox"
          checked={done}
          disabled={disabled}
          onChange={(e) => onChange(e.target.checked)}
          className="h-3.5 w-3.5 cursor-pointer appearance-none rounded-sm border border-border-3 checked:border-brand/50 checked:bg-brand/12 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/50"
        />
        {done && <CheckIcon size={11} className="pointer-events-none absolute inset-0 m-auto text-brand-light" />}
      </span>
      <span className={cx("min-w-0 flex-1", done && "text-muted line-through")}>{text}</span>
    </label>
  );
}
