// Remembers the open labyrinth in this browser, so a refresh does not ask for the words again.
// The browser stores the private key as something it can use but not read, and never the words.

import type { Labyrinth } from "./key";

const STORE = "labyrinth";
const OPEN = "open";

/** False if this browser will not store it, as some private windows will not. */
export async function keep(labyrinth: Labyrinth): Promise<boolean> {
  try {
    await withStore("readwrite", (store) => store.put(labyrinth, OPEN));
    return true;
  } catch {
    return false;
  }
}

export async function recall(): Promise<Labyrinth | undefined> {
  try {
    return await withStore<Labyrinth | undefined>("readonly", (store) => store.get(OPEN));
  } catch {
    return undefined;
  }
}

export async function forget(): Promise<void> {
  await withStore("readwrite", (store) => store.delete(OPEN));
}

function withStore<T>(
  mode: IDBTransactionMode,
  act: (store: IDBObjectStore) => IDBRequest,
): Promise<T> {
  return new Promise((resolve, reject) => {
    const opening = indexedDB.open("nox", 1);
    opening.onupgradeneeded = () => opening.result.createObjectStore(STORE);
    opening.onerror = () => reject(opening.error);
    opening.onsuccess = () => {
      const db = opening.result;
      const failed = (error: unknown) => {
        db.close();
        reject(error);
      };
      try {
        const work = db.transaction(STORE, mode);
        const request = act(work.objectStore(STORE));
        // Only when it is safely stored, not just asked for.
        work.oncomplete = () => {
          db.close();
          resolve(request.result);
        };
        work.onabort = () => failed(work.error);
      } catch (error) {
        failed(error);
      }
    };
  });
}
