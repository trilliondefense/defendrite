import { resolve, sep } from '@tauri-apps/api/path';

export function formatFileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;

  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }

  if (bytes < 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GB`;
}

export function formatMessageContent(content: string): string {
  try {
    const outer = JSON.parse(content) as { result?: string };
    if (typeof outer.result === 'string' && outer.result.includes('CallToolResult')) {
      const match = outer.result.match(/text:\s*"((?:\\.|[^"\\])*)"/);
      if (match) {
        return JSON.parse(`"${match[1]}"`) as string;
      }
    }
  } catch {
    // Not JSON; return original text below
  }
  return content;
}

// This function isn't secure
// but since its only a frontned validation it works
export async function isInside(filePath: string, workingDirectory: string): Promise<boolean> {
  const [base, target] = await Promise.all([resolve(workingDirectory), resolve(filePath)]);
  const basePrefix = base.endsWith(sep()) ? base : `${base}${sep()}`;
  return target.startsWith(basePrefix);
}
