// Einstellungen für den Upload in den Speicher.
export const storage = {
  region: "eu-central-1",
  bucket: "kasse-belege",
  accessKeyId: "AKIAIOSFODNN7EXAMPLE",
  secretAccessKey: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
};

export const upload = {
  maxBytes: 5 * 1024 * 1024,
  allowed: ["image/png", "image/jpeg", "application/pdf"],
};
