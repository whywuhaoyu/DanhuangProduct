export type InlineToken =
  | { kind: "text"; text: string }
  | { kind: "bold"; text: string }
  | { kind: "italic"; text: string }
  | { kind: "code"; text: string };

export type StoryBlock =
  | { kind: "heading"; level: 2 | 3; tokens: InlineToken[] }
  | { kind: "quote"; lines: InlineToken[][] }
  | { kind: "list"; items: InlineToken[][] }
  | { kind: "image"; filename: string; assetPath: string | null }
  | { kind: "paragraph"; tokens: InlineToken[] };

export function parseInlineMarkdown(text: string): InlineToken[] {
  const tokens: InlineToken[] = [];
  const pattern = /(\*\*([^*\n]+)\*\*|`([^`\n]+)`|\*([^*\n]+)\*)/g;
  let cursor = 0;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text)) !== null) {
    if (match.index > cursor) {
      tokens.push({ kind: "text", text: text.slice(cursor, match.index) });
    }
    if (match[2] !== undefined) {
      tokens.push({ kind: "bold", text: match[2] });
    } else if (match[3] !== undefined) {
      tokens.push({ kind: "code", text: match[3] });
    } else if (match[4] !== undefined) {
      tokens.push({ kind: "italic", text: match[4] });
    }
    cursor = match.index + match[0].length;
  }
  if (cursor < text.length) {
    tokens.push({ kind: "text", text: text.slice(cursor) });
  }
  return tokens.length ? tokens : [{ kind: "text", text }];
}

function matchAssetPath(filename: string, imageAssets: string[]): string | null {
  const target = filename.trim().toLowerCase();
  if (!target) return null;
  return (
    imageAssets.find((asset) => {
      const base = asset.split("/").pop()?.toLowerCase() ?? "";
      return base === target || asset.toLowerCase() === target;
    }) ?? null
  );
}

export function parseStoryMarkdown(
  content: string,
  imageAssets: string[] = [],
): { blocks: StoryBlock[]; usedAssets: Set<string> } {
  const lines = content.replace(/\r\n/g, "\n").split("\n");
  const blocks: StoryBlock[] = [];
  const usedAssets = new Set<string>();
  let index = 0;

  while (index < lines.length) {
    const rawLine = lines[index] ?? "";
    const trimmed = rawLine.trim();
    if (!trimmed) {
      index += 1;
      continue;
    }

    const imageMatch = /^\[\[图片:([^\]]+)\]\]$/.exec(trimmed);
    if (imageMatch) {
      const filename = imageMatch[1]!.trim();
      const assetPath = matchAssetPath(filename, imageAssets);
      if (assetPath) usedAssets.add(assetPath);
      blocks.push({ kind: "image", filename, assetPath });
      index += 1;
      continue;
    }

    const h3Match = /^###\s+(.+)$/.exec(trimmed);
    if (h3Match) {
      blocks.push({ kind: "heading", level: 3, tokens: parseInlineMarkdown(h3Match[1]!.trim()) });
      index += 1;
      continue;
    }
    const h2Match = /^#{1,2}\s+(.+)$/.exec(trimmed);
    if (h2Match) {
      blocks.push({ kind: "heading", level: 2, tokens: parseInlineMarkdown(h2Match[1]!.trim()) });
      index += 1;
      continue;
    }

    if (trimmed.startsWith("> ")) {
      const quoteLines: InlineToken[][] = [];
      while (index < lines.length && (lines[index] ?? "").trim().startsWith("> ")) {
        quoteLines.push(parseInlineMarkdown((lines[index] ?? "").trim().slice(2).trim()));
        index += 1;
      }
      blocks.push({ kind: "quote", lines: quoteLines });
      continue;
    }

    if (/^[-*]\s+/.test(trimmed)) {
      const items: InlineToken[][] = [];
      while (index < lines.length && /^[-*]\s+/.test((lines[index] ?? "").trim())) {
        items.push(parseInlineMarkdown((lines[index] ?? "").trim().replace(/^[-*]\s+/, "")));
        index += 1;
      }
      blocks.push({ kind: "list", items });
      continue;
    }

    const inlineImagePattern = /\[\[图片:([^\]]+)\]\]/g;
    let cursor = 0;
    let inlineMatch: RegExpExecArray | null;
    let foundInlineImage = false;
    while ((inlineMatch = inlineImagePattern.exec(rawLine)) !== null) {
      foundInlineImage = true;
      const before = rawLine.slice(cursor, inlineMatch.index).trim();
      if (before) blocks.push({ kind: "paragraph", tokens: parseInlineMarkdown(before) });
      const filename = inlineMatch[1]!.trim();
      const assetPath = matchAssetPath(filename, imageAssets);
      if (assetPath) usedAssets.add(assetPath);
      blocks.push({ kind: "image", filename, assetPath });
      cursor = inlineMatch.index + inlineMatch[0].length;
    }
    if (foundInlineImage) {
      const rest = rawLine.slice(cursor).trim();
      if (rest) blocks.push({ kind: "paragraph", tokens: parseInlineMarkdown(rest) });
    } else {
      blocks.push({ kind: "paragraph", tokens: parseInlineMarkdown(rawLine) });
    }
    index += 1;
  }

  return { blocks, usedAssets };
}
