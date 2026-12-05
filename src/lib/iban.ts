export function compactIban(raw: string): string {
  return raw.replace(/\s+/g, "").toUpperCase();
}

export function iban(raw: string): string {
  return compactIban(raw).replace(/(.{4})(?!$)/g, "$1 ");
}
