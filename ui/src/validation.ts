export class InvalidObservation extends Error {
  override readonly name = "InvalidObservation";
}

export function check(condition: unknown, message: string): asserts condition {
  if (!condition) throw new InvalidObservation(message);
}

export function parse(text: string): unknown {
  try {
    return JSON.parse(text, (_, value: unknown) => {
      if (typeof value === "number") {
        check(Number.isFinite(value) && Math.abs(value) <= Number.MAX_SAFE_INTEGER, "Invalid number");
      }
      return value;
    });
  } catch {
    throw new InvalidObservation("Invalid JSON in capture");
  }
}

export function decode(bytes: ArrayBuffer): string {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    throw new InvalidObservation("Capture must be UTF-8");
  }
}

export async function digest(bytes: ArrayBuffer): Promise<string> {
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(hash), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export function issueId(id: string): boolean {
  return /^[A-Za-z0-9-]+\/[A-Za-z0-9._-]+#[1-9]\d*$/.test(id);
}

export function equal(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((id, i) => id === b[i]);
}
