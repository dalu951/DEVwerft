// Passwörter werden nie gespeichert, nur ein langsam berechneter Fingerabdruck (scrypt mit den
// von OWASP empfohlenen Werten).
import { randomBytes, scrypt, timingSafeEqual } from "node:crypto";
import { promisify } from "node:util";

const derive = promisify(scrypt);
const N = 32768;
const R = 8;
const P = 3;

export async function hashPassword(password) {
  const salt = randomBytes(16);
  const key = await derive(password, salt, 32, { N, r: R, p: P, maxmem: 256 * N * R });
  return ["scrypt", N, R, P, salt.toString("base64url"), key.toString("base64url")].join("$");
}

export async function checkPassword(password, stored) {
  const [, n, r, p, salt, key] = stored.split("$");
  const wanted = Buffer.from(key, "base64url");
  const options = { N: Number(n), r: Number(r), p: Number(p), maxmem: 256 * n * r };
  const given = await derive(password, Buffer.from(salt, "base64url"), wanted.length, options);
  return timingSafeEqual(given, wanted);
}
