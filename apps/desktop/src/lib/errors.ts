/**
 * Turn the English error messages the Rust backends produce into friendly, localized text.
 * Unknown messages are returned unchanged. `app.toast("error", …)` already runs through this; use it directly for
 * error text shown elsewhere (queue rows, inline errors): `friendlyError(String(e))`.
 */
import { t } from "./i18n.svelte";

const clean = (s: string) => s.replace(/^(Error|error):\s*/, "").trim();

export function friendlyError(raw: unknown): string {
  const msg = clean(String(raw ?? ""));
  let m: RegExpMatchArray | null;

  if ((m = msg.match(/^(\S+) → (\S+) needs (.+?), which is not installed/))) return t("err.tool_missing", { from: m[1].toUpperCase(), to: m[2].toUpperCase(), tool: m[3] });
  if ((m = msg.match(/^no conversion route from (\S+) to (\S+)/))) return t("err.no_route", { from: m[1].toUpperCase(), to: m[2].toUpperCase() });
  if ((m = msg.match(/^unknown format '(.+)'/))) return t("err.unknown_format", { format: m[1] });
  if (/^could not detect the format of/.test(msg)) return t("err.undetected");
  if (/^conversion cancel+ed$/i.test(msg) || /^cancel+ed$/i.test(msg)) return t("err.cancelled");
  if ((m = msg.match(/^output '(.+)' already exists/))) return t("err.output_exists", { path: m[1] });
  if ((m = msg.match(/^invalid option '(.+?)': ([\s\S]*)$/))) return t("err.invalid_option", { key: m[1], detail: m[2] });
  if ((m = msg.match(/^'(.+)' is not a file/))) return t("err.not_file", { path: m[1] });
  if (/encrypted PDFs cannot be edited/i.test(msg)) return t("err.pdf_encrypted");
  if (/^could not read the PDF/i.test(msg)) return t("err.pdf_read");

  if (/confirm you're not a bot/i.test(msg)) return t("err.dl_bot");
  if (/video is unavailable or private/i.test(msg)) return t("err.dl_unavailable");
  if (/site or link isn't supported/i.test(msg)) return t("err.dl_unsupported");
  if (/age-restricted/i.test(msg)) return t("err.dl_age");

  // operating system errors (message text is localized by Windows itself, so match the code)
  if (/os error (2|3)\)|no such file or directory|cannot find the (file|path)/i.test(msg)) return t("err.file_not_found");
  if (/os error (5|13)\)|access is denied|permission denied/i.test(msg)) return t("err.permission");
  if (/os error (112|28)\)|not enough space|no space left/i.test(msg)) return t("err.disk_full");
  if (/os error (32|33)\)|used by another process/i.test(msg)) return t("err.in_use");

  if ((m = msg.match(/^(\S+) failed: ([\s\S]*)$/))) {
    const detail = m[2].trim();
    return detail ? t("err.tool_failed", { tool: m[1], detail }) : t("err.tool_failed_short", { tool: m[1] });
  }
  return msg;
}
