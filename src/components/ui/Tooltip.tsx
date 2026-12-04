import React, { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import ReactDOM from "react-dom";

export type TooltipPlacement = "top" | "bottom" | "left" | "right";

interface TooltipProps {
  content: React.ReactNode;
  placement?: TooltipPlacement;
  children: React.ReactElement;
  delayMs?: number;
}

interface Coords {
  top: number;
  left: number;
  ready: boolean;
}

export const Tooltip: React.FC<TooltipProps> = ({
  content,
  placement = "top",
  children,
  delayMs = 180,
}) => {
  const triggerRef = useRef<HTMLDivElement | null>(null);
  const tooltipRef = useRef<HTMLDivElement | null>(null);
  const timerRef = useRef<number | null>(null);

  const [visible, setVisible] = useState(false);
  const [coords, setCoords] = useState<Coords>({ top: 0, left: 0, ready: false });

  const updatePosition = useCallback(() => {
    const triggerEl = triggerRef.current;
    const tipEl = tooltipRef.current;
    if (!triggerEl || !tipEl) return;

    const triggerRect = triggerEl.getBoundingClientRect();
    const tipRect = tipEl.getBoundingClientRect();
    const gap = 8;
    const margin = 8;

    let top = 0;
    let left = 0;

    switch (placement) {
      case "bottom":
        top = triggerRect.bottom + gap;
        left = triggerRect.left + triggerRect.width / 2 - tipRect.width / 2;
        break;
      case "left":
        top = triggerRect.top + triggerRect.height / 2 - tipRect.height / 2;
        left = triggerRect.left - tipRect.width - gap;
        break;
      case "right":
        top = triggerRect.top + triggerRect.height / 2 - tipRect.height / 2;
        left = triggerRect.right + gap;
        break;
      case "top":
      default:
        top = triggerRect.top - tipRect.height - gap;
        left = triggerRect.left + triggerRect.width / 2 - tipRect.width / 2;
        break;
    }

    // Clamp within viewport boundaries so glass cards/sidebar never clip
    const maxLeft = window.innerWidth - tipRect.width - margin;
    const maxTop = window.innerHeight - tipRect.height - margin;

    if (left < margin) left = margin;
    if (left > maxLeft) left = Math.max(margin, maxLeft);

    if (top < margin) {
      top = placement === "top" ? triggerRect.bottom + gap : margin;
    }
    if (top > maxTop) {
      top = placement === "bottom" ? Math.max(margin, triggerRect.top - tipRect.height - gap) : Math.max(margin, maxTop);
    }

    setCoords({ top, left, ready: true });
  }, [placement]);

  const show = () => {
    if (timerRef.current) window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(() => {
      setVisible(true);
    }, delayMs);
  };

  const hide = () => {
    if (timerRef.current) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    setVisible(false);
    setCoords((prev) => ({ ...prev, ready: false }));
  };

  useLayoutEffect(() => {
    if (visible) {
      updatePosition();
    }
  }, [visible, content, updatePosition]);

  useEffect(() => {
    if (!visible) return;
    window.addEventListener("resize", updatePosition);
    window.addEventListener("scroll", updatePosition, true);
    return () => {
      window.removeEventListener("resize", updatePosition);
      window.removeEventListener("scroll", updatePosition, true);
    };
  }, [visible, updatePosition]);

  useEffect(() => {
    return () => {
      if (timerRef.current) window.clearTimeout(timerRef.current);
    };
  }, []);

  return (
    <>
      <div
        ref={triggerRef}
        className="inline-flex"
        onMouseEnter={show}
        onMouseLeave={hide}
        onFocus={show}
        onBlur={hide}
      >
        {children}
      </div>
      {visible &&
        content &&
        ReactDOM.createPortal(
          <div
            ref={tooltipRef}
            role="tooltip"
            style={{
              position: "fixed",
              top: `${coords.top}px`,
              left: `${coords.left}px`,
              zIndex: 9999,
              opacity: coords.ready ? 1 : 0,
            }}
            className="pointer-events-none max-w-xs rounded-lg border border-white/15 bg-zinc-900/95 px-2.5 py-1.5 text-xs font-medium text-zinc-100 shadow-2xl backdrop-blur-xl transition-opacity duration-100"
          >
            {content}
          </div>,
          document.body
        )}
    </>
  );
};
