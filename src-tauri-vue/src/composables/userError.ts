const unsafeDetail = /(?:[A-Z]:\\|\\\\|\/(?:Users|home|var|tmp)\/|panicked at|panic|stack trace|\.rs:\d+|\.json(?:\s|:).*[\\/])/i;
const controlCharacters = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F]/g;

export function toUserFacingError(reason: unknown, fallback: string) {
  const structuredMessage =
    typeof reason === "object" && reason !== null && "message" in reason
      ? (reason as { message?: unknown }).message
      : undefined;
  const raw = reason instanceof Error
    ? reason.message
    : typeof structuredMessage === "string"
      ? structuredMessage
      : String(reason ?? "");
  const message = raw.replace(controlCharacters, "").trim();
  if (!message || message.length > 180 || unsafeDetail.test(message)) return fallback;
  return message;
}
