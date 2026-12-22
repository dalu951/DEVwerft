/**
 * Einfacher Speicher-Cache für dynamisch geladene Module/Ansichten.
 * Verhindert doppelte Imports bei schnellen Wechseln und gibt Fehler für
 * einen späteren Neuversuch wieder frei.
 */
export class LazyCache<T = unknown> {
  #values = new Map<string, T>();
  #pending = new Map<string, Promise<T>>();

  get(key: string): T | undefined {
    return this.#values.get(key);
  }

  load(key: string, loader: () => Promise<T>): Promise<T> {
    if (this.#values.has(key)) {
      return Promise.resolve(this.#values.get(key) as T);
    }
    const existing = this.#pending.get(key);
    if (existing) return existing;

    const promise = loader().then(
      (value) => {
        this.#pending.delete(key);
        this.#values.set(key, value);
        return value;
      },
      (err) => {
        this.#pending.delete(key);
        throw err;
      },
    );
    this.#pending.set(key, promise);
    return promise;
  }

  clear(key?: string): void {
    if (key === undefined) {
      this.#values.clear();
      this.#pending.clear();
    } else {
      this.#values.delete(key);
      this.#pending.delete(key);
    }
  }
}

export const viewCache = new LazyCache<unknown>();
