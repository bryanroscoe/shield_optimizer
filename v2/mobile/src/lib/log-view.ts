// Splits log and report text into colored parts for LogView. Pure and
// dependency-free: it only classifies, it never builds markup, so the text is
// always rendered as text.
//
// Recognized shapes: the app's frontend call ring (`[12:00:00.000] OK  cmd`),
// the native tracing log (`2026-12-02T10:00:00.000Z  WARN target: msg`),
// logcat threadtime and brief lines, markdown headings, fences and `- Key:
// value` items in reports, and `"key": value` JSON lines. Anything else is
// plain, with a fallback for lines that say they failed.

/// The color of a line's message.
export type LogTone = "plain" | "error" | "warn" | "info" | "debug" | "heading" | "section";

/// The color of one part of a line. Parts without a kind take the line's tone.
export type LogPartKind = "time" | "meta" | "tag" | "key" | "ok" | "fail" | "error" | "warn" | "info" | "debug";

export interface LogPart {
  text: string;
  kind?: LogPartKind;
}

export interface LogLine {
  tone: LogTone;
  parts: LogPart[];
}

type Level = "debug" | "info" | "warn" | "error";

const LEVEL_TONE: Record<string, Level> = {
  TRACE: "debug",
  DEBUG: "debug",
  INFO: "info",
  WARN: "warn",
  ERROR: "error",
  V: "debug",
  D: "debug",
  I: "info",
  W: "warn",
  E: "error",
  F: "error",
  A: "error",
};

function levelPart(level: string): LogPart {
  return { text: level, kind: LEVEL_TONE[level] };
}

const FRONTEND = /^(\[\d{2}:\d{2}:\d{2}\.\d{3}\])( )(OK |ERR)( )(\S+)(.*)$/;
const TRACING = /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z?)(\s+)(TRACE|DEBUG|INFO|WARN|ERROR)(\s+)((?:[\w:{}=., -]+?:\s)?)(.*)$/;
const THREADTIME = /^(\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d{3})(\s+\d+\s+\d+\s+)([VDIWEFA])(\s+)(.*?:)(.*)$/;
const BRIEF = /^([VDIWEFA])(\/)([^(]*)(\(\s*\d+\))(:)(.*)$/;
const HEADING = /^(#{1,6})\s/;
const LIST_ITEM = /^(\s*[-*] )([^:]{1,60}:)(\s.*)?$/;
const JSON_KEY = /^(\s*)("(?:[^"\\]|\\.)*")(\s*:)(.*)$/;
const FAILED_WORD = /\b(error|errors|failed|failure|fatal|panic|panicked|exception|denied|refused|unreachable)\b/i;
const WARN_WORD = /\b(warn|warning)\b/i;

/// One line, classified. Lossless: the parts joined give the line back.
export function classifyLogLine(line: string): LogLine {
  let m: RegExpExecArray | null;

  if ((m = FRONTEND.exec(line))) {
    const ok = m[3] === "OK ";
    return {
      tone: ok ? "plain" : "error",
      parts: [
        { text: m[1], kind: "time" },
        { text: m[2] },
        { text: m[3], kind: ok ? "ok" : "fail" },
        { text: m[4] },
        { text: m[5], kind: "tag" },
        { text: m[6] },
      ],
    };
  }

  if ((m = TRACING.exec(line))) {
    return {
      tone: LEVEL_TONE[m[3]],
      parts: [
        { text: m[1], kind: "time" },
        { text: m[2] },
        levelPart(m[3]),
        { text: m[4] },
        { text: m[5], kind: "meta" },
        { text: m[6] },
      ],
    };
  }

  if ((m = THREADTIME.exec(line))) {
    return {
      tone: LEVEL_TONE[m[3]],
      parts: [
        { text: m[1], kind: "time" },
        { text: m[2], kind: "meta" },
        levelPart(m[3]),
        { text: m[4] },
        { text: m[5], kind: "tag" },
        { text: m[6] },
      ],
    };
  }

  if ((m = BRIEF.exec(line))) {
    return {
      tone: LEVEL_TONE[m[1]],
      parts: [
        levelPart(m[1]),
        { text: m[2], kind: "meta" },
        { text: m[3], kind: "tag" },
        { text: m[4], kind: "meta" },
        { text: m[5], kind: "meta" },
        { text: m[6] },
      ],
    };
  }

  if ((m = HEADING.exec(line))) {
    return { tone: m[1].length <= 2 ? "section" : "heading", parts: [{ text: line }] };
  }

  if (line.startsWith("```") || line.startsWith("--------- ")) {
    return { tone: "debug", parts: [{ text: line }] };
  }

  if ((m = LIST_ITEM.exec(line))) {
    const value = m[3] ?? "";
    const word = value.trim().toLowerCase();
    const kind: LogPartKind | undefined = word === "ok" ? "ok" : word === "failed" ? "fail" : undefined;
    return {
      tone: "plain",
      parts: [{ text: m[1], kind: "meta" }, { text: m[2], kind: "key" }, ...(value ? [{ text: value, kind }] : [])],
    };
  }

  if ((m = JSON_KEY.exec(line))) {
    return {
      tone: "plain",
      parts: [{ text: m[1] }, { text: m[2], kind: "key" }, { text: m[3], kind: "meta" }, { text: m[4] }],
    };
  }

  if (FAILED_WORD.test(line)) return { tone: "error", parts: [{ text: line }] };
  if (WARN_WORD.test(line)) return { tone: "warn", parts: [{ text: line }] };
  return { tone: "plain", parts: [{ text: line }] };
}

/// Every line of `text`, classified, dropping empty parts.
export function classifyLog(text: string): LogLine[] {
  if (!text) return [];
  return text.split("\n").map((raw) => {
    const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
    const classified = classifyLogLine(line);
    classified.parts = classified.parts.filter((part) => part.text !== "");
    return classified;
  });
}
