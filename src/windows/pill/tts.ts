/**
 * Lightweight zero-RAM multilingual Text-to-Speech helper using native Web Speech API
 * (uses installed Windows SAPI / natural voices offline with 0 KB bundle overhead).
 */

export function detectSpeechLang(text: string): string {
  if (/[\u4e00-\u9fff]/.test(text)) {
    return "zh-CN";
  }
  const lower = text.toLowerCase();
  if (
    /\b(yang|dan|tidak|kamu|saya|aku|untuk|dengan|bisa|sudah|belum|mau|jangan|adalah)\b/.test(
      lower,
    )
  ) {
    return "id-ID";
  }
  if (/\b(ako|ikaw|hindi|ang|mga|nang|para|pero|kasi|pwede|salamat)\b/.test(lower)) {
    return "tl-PH";
  }
  return "en-US";
}

function stripMarkdownForSpeech(markdown: string): string {
  return markdown
    .replace(/```[\s\S]*?```/g, " kode telah ditampilkan. ")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/[#>*_~|-]+/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 600);
}

export function stopSpeaking() {
  if (typeof window !== "undefined" && "speechSynthesis" in window) {
    window.speechSynthesis.cancel();
  }
}

export function speakText(rawText: string, onEnd?: () => void): boolean {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) {
    return false;
  }
  const clean = stripMarkdownForSpeech(rawText);
  if (!clean) return false;

  const synth = window.speechSynthesis;
  synth.cancel();

  const lang = detectSpeechLang(clean);
  const utter = new SpeechSynthesisUtterance(clean);
  utter.lang = lang;
  utter.rate = 1.02;

  const voices = synth.getVoices();
  const prefix = lang.split("-")[0];
  const matched =
    voices.find((v) => v.lang.toLowerCase() === lang.toLowerCase()) ??
    voices.find((v) => v.lang.toLowerCase().startsWith(prefix));
  if (matched) {
    utter.voice = matched;
  }

  utter.onend = () => onEnd?.();
  utter.onerror = () => onEnd?.();
  synth.speak(utter);
  return true;
}
