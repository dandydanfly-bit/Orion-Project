/**
 * Lightweight continuous hands-free "Hey Orion" wake-word listener using WebView2's native
 * SpeechRecognition engine (0 KB bundle overhead, hard-stopped immediately on Snooze or disable).
 */

interface SpeechRecognitionAlternativeLike {
  transcript: string;
}

interface SpeechRecognitionResultLike {
  isFinal: boolean;
  length: number;
  [index: number]: SpeechRecognitionAlternativeLike;
}

interface SpeechRecognitionEventLike {
  resultIndex: number;
  results: {
    length: number;
    [index: number]: SpeechRecognitionResultLike;
  };
}

interface SpeechRecognitionLike {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((ev: SpeechRecognitionEventLike) => void) | null;
  onerror: ((ev: { error: string }) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
  abort: () => void;
}

type SpeechRecognitionCtor = new () => SpeechRecognitionLike;

const WAKE_REGEX = /\b(?:hey|hei|hai|halo|helo|ok|oke)\s+orion\b[,.:!?\s-]*(.*)/i;
const DIRECT_ORION_REGEX = /^\s*orion\b[,.:!?\s-]+(.+)/i;

export function parseWakeUtterance(raw: string): { matched: boolean; command: string } {
  const clean = raw.trim();
  if (!clean) return { matched: false, command: "" };

  const wake = clean.match(WAKE_REGEX);
  if (wake) {
    return { matched: true, command: (wake[1] ?? "").trim() };
  }
  const direct = clean.match(DIRECT_ORION_REGEX);
  if (direct) {
    return { matched: true, command: (direct[1] ?? "").trim() };
  }
  return { matched: false, command: "" };
}

export interface WakeWordController {
  stop: () => void;
}

export function startWakeWordListener(opts: {
  lang: string;
  onCommand: (command: string) => void;
  onWakeOnly: () => void;
}): WakeWordController | null {
  const win = window as unknown as {
    SpeechRecognition?: SpeechRecognitionCtor;
    webkitSpeechRecognition?: SpeechRecognitionCtor;
  };
  const Ctor = win.SpeechRecognition ?? win.webkitSpeechRecognition;
  if (!Ctor) {
    return null;
  }

  let stopped = false;
  let restartTimer: number | null = null;
  let rec: SpeechRecognitionLike | null = null;

  const launch = () => {
    if (stopped) return;
    try {
      rec = new Ctor();
      rec.continuous = true;
      rec.interimResults = false;
      rec.lang = opts.lang || "id-ID";

      rec.onresult = (ev) => {
        for (let i = ev.resultIndex; i < ev.results.length; i++) {
          const res = ev.results[i];
          if (!res?.isFinal) continue;
          const transcript = res[0]?.transcript ?? "";
          const parsed = parseWakeUtterance(transcript);
          if (parsed.matched) {
            if (parsed.command.length >= 2) {
              opts.onCommand(parsed.command);
            } else {
              opts.onWakeOnly();
            }
          }
        }
      };

      rec.onerror = (ev) => {
        if (ev.error === "not-allowed" || ev.error === "service-not-allowed") {
          stopped = true;
        }
      };

      rec.onend = () => {
        if (stopped) return;
        restartTimer = window.setTimeout(() => {
          launch();
        }, 700);
      };

      rec.start();
    } catch {
      // Ignore transient startup errors; retry calmly if still enabled.
      if (!stopped) {
        restartTimer = window.setTimeout(() => {
          launch();
        }, 2000);
      }
    }
  };

  launch();

  return {
    stop: () => {
      stopped = true;
      if (restartTimer !== null) {
        window.clearTimeout(restartTimer);
        restartTimer = null;
      }
      try {
        rec?.abort();
      } catch {
        // Ignore abort errors during teardown.
      }
      rec = null;
    },
  };
}
