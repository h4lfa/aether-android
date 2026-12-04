import React from "react";

interface ToggleSwitchProps {
  checked: boolean;
  onChange: () => void;
  ariaLabel: string;
  disabled?: boolean;
}

export const ToggleSwitch: React.FC<ToggleSwitchProps> = ({
  checked,
  onChange,
  ariaLabel,
  disabled = false,
}) => {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={onChange}
      className="inline-flex min-h-[44px] min-w-[52px] shrink-0 cursor-pointer items-center justify-end disabled:cursor-not-allowed disabled:opacity-50"
    >
      <span
        className={`relative inline-flex h-7 w-12 items-center rounded-full border p-0.5 transition-colors duration-150 ${
          checked
            ? "justify-end border-white/80 bg-[var(--accent)] shadow-[0_0_12px_rgba(255,255,255,0.2)]"
            : "justify-start border-white/30 bg-zinc-800 hover:bg-zinc-700"
        }`}
      >
        <span
          className={`h-5 w-5 rounded-full shadow-md transition-colors duration-150 ${
            checked ? "bg-[var(--accent-foreground)]" : "bg-zinc-100"
          }`}
        />
      </span>
    </button>
  );
};
