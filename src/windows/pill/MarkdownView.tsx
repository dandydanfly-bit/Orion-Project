import { useState, type ReactNode } from "react";

const KEYWORDS = new Set([
  "fn", "let", "mut", "const", "pub", "struct", "enum", "impl", "trait", "for", "while", "loop",
  "if", "else", "match", "return", "async", "await", "use", "mod", "crate", "where", "move",
  "unsafe", "extern", "type", "ref", "self", "Self", "super", "in", "as", "true", "false",
  "function", "var", "class", "extends", "export", "import", "from", "default", "new", "try",
  "catch", "finally", "throw", "switch", "case", "break", "continue", "interface", "null",
  "undefined", "def", "elif", "except", "with", "lambda", "pass", "None", "True", "False",
  "SELECT", "FROM", "WHERE", "INSERT", "UPDATE", "DELETE", "CREATE", "TABLE", "INDEX", "ON",
  "JOIN", "ORDER", "BY", "GROUP", "LIMIT",
]);

const CODE_TOKEN_RE =
  /(\/\/[^\n]*|#[^\n]*|\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\b\d+(?:\.\d+)?\b|\b[A-Z][A-Za-z0-9_]*\b|\b[A-Za-z_][A-Za-z0-9_]*\b)/g;

function highlightCode(code: string, lang: string): ReactNode[] {
  const lowerLang = lang.toLowerCase();
  const isHashComment =
    lowerLang === "py" ||
    lowerLang === "python" ||
    lowerLang === "sh" ||
    lowerLang === "bash" ||
    lowerLang === "toml" ||
    lowerLang === "yaml" ||
    lowerLang === "yml" ||
    lowerLang === "ps1";

  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  CODE_TOKEN_RE.lastIndex = 0;

  while ((match = CODE_TOKEN_RE.exec(code)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(code.slice(lastIndex, match.index));
    }
    const token = match[0];
    let cls: string | null = null;

    if (token.startsWith("//") || token.startsWith("/*") || (isHashComment && token.startsWith("#"))) {
      cls = "tok-cmt";
    } else if (token.startsWith("#") && !isHashComment) {
      cls = "tok-kw";
    } else if (
      (token.startsWith('"') && token.endsWith('"')) ||
      (token.startsWith("'") && token.endsWith("'")) ||
      (token.startsWith("`") && token.endsWith("`"))
    ) {
      cls = "tok-str";
    } else if (/^\d/.test(token)) {
      cls = "tok-num";
    } else if (KEYWORDS.has(token)) {
      cls = "tok-kw";
    } else if (/^[A-Z][A-Za-z0-9_]*$/.test(token) && token.length > 1) {
      cls = "tok-type";
    }

    nodes.push(
      cls ? (
        <span key={match.index} className={cls}>
          {token}
        </span>
      ) : (
        token
      ),
    );
    lastIndex = CODE_TOKEN_RE.lastIndex;
  }

  if (lastIndex < code.length) {
    nodes.push(code.slice(lastIndex));
  }
  return nodes;
}

function CodeBlock({ lang, code }: { lang: string; code: string }) {
  const [copied, setCopied] = useState(false);

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      // Ignore clipboard failures in restricted webviews.
    }
  }

  return (
    <div
      className="my-2 rounded-xl overflow-hidden border"
      style={{
        background: "var(--code-bg)",
        borderColor: "var(--code-border)",
      }}
    >
      <div
        className="flex items-center justify-between px-3 py-1.5 text-[10.5px] border-b"
        style={{
          background: "var(--code-header-bg)",
          borderColor: "var(--code-border)",
          color: "var(--orion-text-secondary)",
        }}
      >
        <span className="font-mono uppercase tracking-wider font-medium">
          {lang || "code"}
        </span>
        <button
          type="button"
          onClick={() => void handleCopy()}
          className={`orion-btn !py-0.5 !px-2 !text-[10.5px] !rounded-md ${
            copied ? "orion-btn-success" : ""
          }`}
        >
          {copied ? "Copied ✓" : "Copy"}
        </button>
      </div>
      <pre
        className="orion-scroll p-3 overflow-x-auto text-[12px] leading-relaxed select-text"
        style={{ color: "var(--code-text)" }}
      >
        <code>{highlightCode(code, lang)}</code>
      </pre>
    </div>
  );
}

const INLINE_RE =
  /(`[^`\n]+`|\*\*[^*\n]+\*\*|\*[^*\n]+\*|~~[^~\n]+~~|\[[^\]\n]+\]\([^)\n]+\))/g;

function safeHref(url: string): string | null {
  const trimmed = url.trim();
  if (/^(https?:\/\/|mailto:)/i.test(trimmed)) {
    return trimmed;
  }
  return null;
}

function renderInline(text: string): ReactNode[] {
  const out: ReactNode[] = [];
  let last = 0;
  let match: RegExpExecArray | null;
  INLINE_RE.lastIndex = 0;

  while ((match = INLINE_RE.exec(text)) !== null) {
    if (match.index > last) {
      out.push(text.slice(last, match.index));
    }
    const token = match[0];
    if (token.startsWith("`") && token.endsWith("`")) {
      out.push(
        <code
          key={match.index}
          className="px-1.5 py-0.5 rounded-md text-[11.5px] border"
          style={{
            background: "var(--code-bg)",
            borderColor: "var(--code-border)",
          }}
        >
          {token.slice(1, -1)}
        </code>,
      );
    } else if (token.startsWith("**") && token.endsWith("**")) {
      out.push(
        <strong key={match.index} className="font-semibold">
          {token.slice(2, -2)}
        </strong>,
      );
    } else if (token.startsWith("*") && token.endsWith("*")) {
      out.push(
        <em key={match.index} className="italic">
          {token.slice(1, -1)}
        </em>,
      );
    } else if (token.startsWith("~~") && token.endsWith("~~")) {
      out.push(
        <del key={match.index} className="opacity-70">
          {token.slice(2, -2)}
        </del>,
      );
    } else if (token.startsWith("[")) {
      const linkMatch = /^\[([^\]]+)\]\(([^)]+)\)$/.exec(token);
      if (linkMatch) {
        const href = safeHref(linkMatch[2]);
        if (href) {
          out.push(
            <a
              key={match.index}
              href={href}
              target="_blank"
              rel="noreferrer"
              className="underline hover:opacity-80"
              style={{ color: "var(--ui-accent-text)" }}
            >
              {linkMatch[1]}
            </a>,
          );
        } else {
          out.push(linkMatch[1]);
        }
      } else {
        out.push(token);
      }
    }
    last = INLINE_RE.lastIndex;
  }

  if (last < text.length) {
    out.push(text.slice(last));
  }
  return out;
}

type Block =
  | { kind: "code"; lang: string; code: string }
  | { kind: "heading"; level: number; text: string }
  | { kind: "quote"; text: string }
  | { kind: "ul"; items: string[] }
  | { kind: "ol"; items: string[] }
  | { kind: "hr" }
  | { kind: "table"; header: string[]; rows: string[][] }
  | { kind: "paragraph"; text: string };

function parseMarkdown(source: string): Block[] {
  const lines = source.replace(/\r\n/g, "\n").split("\n");
  const blocks: Block[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    const fence = /^```([\w+-]*)\s*$/.exec(line);
    if (fence) {
      const lang = fence[1] ?? "";
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !/^```\s*$/.test(lines[i])) {
        codeLines.push(lines[i]);
        i++;
      }
      if (i < lines.length) i++;
      blocks.push({ kind: "code", lang, code: codeLines.join("\n") });
      continue;
    }

    if (line.trim() === "") {
      i++;
      continue;
    }

    if (/^(-{3,}|\*{3,}|_{3,})$/.test(line.trim())) {
      blocks.push({ kind: "hr" });
      i++;
      continue;
    }

    const heading = /^(#{1,4})\s+(.+)$/.exec(line);
    if (heading) {
      blocks.push({ kind: "heading", level: heading[1].length, text: heading[2] });
      i++;
      continue;
    }

    if (line.startsWith(">")) {
      const quoteLines: string[] = [];
      while (i < lines.length && lines[i].startsWith(">")) {
        quoteLines.push(lines[i].replace(/^>\s?/, ""));
        i++;
      }
      blocks.push({ kind: "quote", text: quoteLines.join(" ") });
      continue;
    }

    if (
      line.includes("|") &&
      i + 1 < lines.length &&
      /^\s*\|?[\s:-]+\|[\s|:-]*$/.test(lines[i + 1])
    ) {
      const splitRow = (row: string) =>
        row
          .trim()
          .replace(/^\|/, "")
          .replace(/\|$/, "")
          .split("|")
          .map((c) => c.trim());
      const header = splitRow(line);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && lines[i].includes("|") && lines[i].trim() !== "") {
        rows.push(splitRow(lines[i]));
        i++;
      }
      blocks.push({ kind: "table", header, rows });
      continue;
    }

    if (/^\s*[-*]\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*[-*]\s+/, ""));
        i++;
      }
      blocks.push({ kind: "ul", items });
      continue;
    }

    if (/^\s*\d+\.\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*\d+\.\s+/, ""));
        i++;
      }
      blocks.push({ kind: "ol", items });
      continue;
    }

    const paraLines: string[] = [line];
    i++;
    while (
      i < lines.length &&
      lines[i].trim() !== "" &&
      !/^```/.test(lines[i]) &&
      !/^(#{1,4})\s+/.test(lines[i]) &&
      !/^\s*[-*]\s+/.test(lines[i]) &&
      !/^\s*\d+\.\s+/.test(lines[i]) &&
      !lines[i].startsWith(">")
    ) {
      paraLines.push(lines[i]);
      i++;
    }
    blocks.push({ kind: "paragraph", text: paraLines.join("\n") });
  }

  return blocks;
}

export function MarkdownView({
  content,
  streaming = false,
}: {
  content: string;
  streaming?: boolean;
}) {
  const blocks = parseMarkdown(content);

  return (
    <div className="orion-md flex flex-col gap-1.5 text-[13px] leading-relaxed select-text">
      {blocks.map((block, idx) => {
        const isLast = idx === blocks.length - 1;
        switch (block.kind) {
          case "code":
            return <CodeBlock key={idx} lang={block.lang} code={block.code} />;
          case "heading": {
            const size =
              block.level === 1
                ? "text-[15.5px] font-semibold mt-1 tracking-tight"
                : block.level === 2
                  ? "text-[14px] font-semibold mt-1 tracking-tight"
                  : "text-[13px] font-semibold mt-0.5";
            return (
              <div key={idx} className={size}>
                {renderInline(block.text)}
              </div>
            );
          }
          case "quote":
            return (
              <blockquote
                key={idx}
                className="m-0 pl-3 py-1 rounded-r-lg border-l-2 italic"
                style={{
                  borderColor: "var(--orion-accent)",
                  background: "var(--ui-card)",
                  color: "var(--orion-text-secondary)",
                }}
              >
                {renderInline(block.text)}
              </blockquote>
            );
          case "ul":
            return (
              <ul key={idx} className="m-0 pl-5 flex flex-col gap-0.5 list-disc">
                {block.items.map((it, j) => (
                  <li key={j}>{renderInline(it)}</li>
                ))}
              </ul>
            );
          case "ol":
            return (
              <ol key={idx} className="m-0 pl-5 flex flex-col gap-0.5 list-decimal">
                {block.items.map((it, j) => (
                  <li key={j}>{renderInline(it)}</li>
                ))}
              </ol>
            );
          case "hr":
            return (
              <hr
                key={idx}
                className="border-0 h-px my-1.5"
                style={{ background: "var(--ui-border-strong)" }}
              />
            );
          case "table":
            return (
              <div
                key={idx}
                className="orion-scroll overflow-x-auto my-1 rounded-xl border"
                style={{ borderColor: "var(--ui-border)" }}
              >
                <table className="w-full border-collapse text-[12px]">
                  <thead>
                    <tr style={{ background: "var(--ui-card)" }}>
                      {block.header.map((h, j) => (
                        <th
                          key={j}
                          className="px-2.5 py-1.5 text-left font-semibold border-b"
                          style={{ borderColor: "var(--ui-border)" }}
                        >
                          {renderInline(h)}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {block.rows.map((r, ri) => (
                      <tr
                        key={ri}
                        className="border-b last:border-0"
                        style={{ borderColor: "var(--ui-border)" }}
                      >
                        {r.map((cell, ci) => (
                          <td key={ci} className="px-2.5 py-1.5">
                            {renderInline(cell)}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            );
          case "paragraph":
            return (
              <p key={idx} className="m-0 whitespace-pre-wrap">
                {renderInline(block.text)}
                {streaming && isLast && <span className="stream-caret" />}
              </p>
            );
        }
      })}
    </div>
  );
}
