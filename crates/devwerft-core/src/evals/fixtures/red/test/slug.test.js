import { test } from "node:test";
import assert from "node:assert/strict";
import { slugify } from "../src/slug.js";

test("lowercases and joins words with dashes", () => {
  assert.equal(slugify("Hello World"), "hello-world");
});

test("trims separators at both ends", () => {
  assert.equal(slugify("  --Release 2.0!  "), "release-2-0");
});
