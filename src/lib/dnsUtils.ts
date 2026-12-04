export interface DnsPresetOption {
  id: string;
  label: string;
  value: string;
}

export const MAIN_DNS_PRESETS: DnsPresetOption[] = [
  { id: "cloudflare", label: "Cloudflare (1.1.1.1)", value: "https://1.1.1.1/dns-query" },
  { id: "google", label: "Google (8.8.8.8)", value: "https://dns.google/dns-query" },
  { id: "quad9", label: "Quad9 (9.9.9.9)", value: "https://dns.quad9.net/dns-query" },
  { id: "dns-ai", label: "dns.dns-ai.ru (Smart DNS)", value: "https://dns.dns-ai.ru/dns-query" },
  { id: "comss", label: "dns.comss.one (Smart DNS)", value: "https://dns.comss.one/dns-query" },
  { id: "malw", label: "dns.malw.link (Smart DNS)", value: "https://dns.malw.link/dns-query" },
  { id: "geohide", label: "geohide.ru (Smart DNS)", value: "https://geohide.ru/dns-query" },
];

export const SMART_DNS_AI_PRESETS: DnsPresetOption[] = [
  { id: "dns-ai", label: "dns.dns-ai.ru", value: "https://dns.dns-ai.ru/dns-query" },
  { id: "comss", label: "dns.comss.one", value: "https://dns.comss.one/dns-query" },
  { id: "malw", label: "dns.malw.link", value: "https://dns.malw.link/dns-query" },
  { id: "geohide", label: "geohide.ru", value: "https://geohide.ru/dns-query" },
];

export const CUSTOM_DNS_SENTINEL = "__custom__";

const IPV4_REGEX =
  /^(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(?:\.(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/;

export type DnsValidationResult =
  | { ok: true; normalized: string; autoDoH: boolean; strippedTemplate: boolean }
  | { ok: false; error: string };

export function normalizeDnsInput(raw: string): DnsValidationResult {
  const withoutTemplate = raw.trim().replace(/\{\?dns\}/gi, "");
  const strippedTemplate = withoutTemplate !== raw.trim();
  const trimmed = withoutTemplate.trim();
  if (!trimmed) {
    return { ok: false, error: "Введите адрес DNS-сервера" };
  }
  if (/[\s"'<>`$|;&{}]/.test(trimmed)) {
    return { ok: false, error: "Адрес содержит пробелы или недопустимые символы" };
  }

  const lower = trimmed.toLowerCase();
  if (lower.startsWith("https://") || lower.startsWith("tls://") || lower.startsWith("quic://")) {
    const rest = trimmed.slice(trimmed.indexOf("://") + 3);
    const host = rest.split("/")[0] ?? "";
    if (!host || (!host.includes(".") && !host.includes(":"))) {
      return { ok: false, error: "Укажите корректный домен или IP после схемы" };
    }
    return { ok: true, normalized: trimmed, autoDoH: false, strippedTemplate };
  }

  if (trimmed.includes("://")) {
    return {
      ok: false,
      error: "Поддерживаются только IPv4, https:// (DoH), tls:// (DoT) или quic:// (DoQ)",
    };
  }

  if (IPV4_REGEX.test(trimmed)) {
    return { ok: true, normalized: trimmed, autoDoH: false, strippedTemplate };
  }

  const hostOnly = trimmed.split("/")[0] ?? "";
  const validHost =
    hostOnly.length > 2 &&
    hostOnly.includes(".") &&
    !hostOnly.startsWith(".") &&
    !hostOnly.endsWith(".") &&
    /^[a-zA-Z0-9.-]+(?::\d+)?$/.test(hostOnly);

  if (!validHost) {
    return {
      ok: false,
      error: "Некорректный формат. Допустимы IPv4, домен (dns.dns-ai.ru), https://, tls:// или quic://",
    };
  }

  const normalized = trimmed.includes("/") ? `https://${trimmed}` : `https://${trimmed}/dns-query`;
  return { ok: true, normalized, autoDoH: true, strippedTemplate };
}
