// What a labyrinth's key signs to make a request. The browser and the Worker both build it
// here, so they always agree. The time is in milliseconds since 1970.
export function signedText(method: string, path: string, time: string): Uint8Array<ArrayBuffer> {
  return new TextEncoder().encode(`nox request\n${method} ${path}\n${time}`);
}
