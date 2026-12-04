import React from "react";

interface AetherLogoProps {
  className?: string;
}

export const AetherLogo: React.FC<AetherLogoProps> = ({ className = "w-6 h-6" }) => {
  return (
    <svg
      viewBox="0 0 32 32"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      className={className}
      aria-label="Aether"
    >
      <circle
        cx="16"
        cy="16.5"
        r="12.5"
        stroke="var(--accent)"
        strokeOpacity="0.38"
        strokeWidth="1.5"
      />
      <path
        d="M16 6.5L7.5 24.5H11.6L13.3 20.6H18.7L20.4 24.5H24.5L16 6.5ZM14.5 17.5L16 13.8L17.5 17.5H14.5Z"
        fill="var(--accent)"
      />
    </svg>
  );
};
