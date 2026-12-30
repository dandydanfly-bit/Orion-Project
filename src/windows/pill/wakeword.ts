/**
 * Lightweight continuous hands-free voice listener using WebView2's native SpeechRecognition:
 * - `wake_word`: listens for "Hey Orion" (including Indonesian phonetic variants like "Hai Rion",
 *   "Halo Orian", "Hey Orin").
 * - `full_mic`: 100% continuous conversation mode — sends every spoken sentence directly to Orion
 *   without repeating "Hey Orion" until Voice Listening is turned OFF, Snoozed, or laptop mic (F9) is muted.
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

// Matches Indonesian/English phonetic variations ("Hey Orion", "Hai Rion", "Halo Orian", "Oke Orin")
const WAKE_REGEX =
  /\b(?:hey|hei|hai|halo|helo|hi|ok|oke)\s+(?:orion|rion|orian|orin|oryon|o\s+rion)\b[,.:!?\s-]*(.*)/i;
const DIRECT_ORION_REGEX = /^\s*(?:orion|rion|orian|oryon)\b[,.:!?\s-]+(.+)/i;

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

export function startContinuousVoiceListener(opts: {
  mode: "wake_word" | "full_mic";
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
          const transcript = (res[0]?.transcript ?? "").trim();
          if (transcript.length < 2) continue;

          if (opts.mode === "full_mic") {
            // Strip optional wake prefix if user happened to say "Orion, ..." anyway
            const parsed = parseWakeUtterance(transcript);
            const cleanCmd = parsed.matched && parsed.command.length >= 2 ? parsed.command : transcript;
            opts.onCommand(cleanCmd);
          } else {
            const parsed = parseWakeUtterance(transcript);
            if (parsed.matched) {
              if (parsed.command.length >= 2) {
                opts.onCommand(parsed.command);
              } else {
                opts.onWakeOnly();
              }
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
        }, 500);
      };

      rec.start();
    } catch {
      if (!stopped) {
        restartTimer = window.setTimeout(() => {
          launch();
        }, 1600);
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
