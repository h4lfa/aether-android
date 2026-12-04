/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  darkMode: "class",
  theme: {
    extend: {
      screens: {
        wide: { raw: "(min-width: 768px), (orientation: landscape) and (min-width: 540px)" },
      },
      colors: {
        obsidian: "#000000",
        accent: "var(--accent)",
        "accent-fg": "var(--accent-foreground)",
      },
      fontFamily: {
        sans: [
          "Inter",
          "Roboto",
          "system-ui",
          "-apple-system",
          "sans-serif",
        ],
        mono: [
          "JetBrains Mono",
          "Roboto Mono",
          "monospace",
        ],
      },
      boxShadow: {
        glow: "0 0 28px -6px var(--accent-glow)",
      },
    },
  },
  plugins: [],
};
