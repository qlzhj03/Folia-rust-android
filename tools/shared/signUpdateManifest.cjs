// Signs a release manifest with Ed25519 and verifies it against updater.rs's PUBLIC_KEY.
'use strict';

const crypto = require('crypto');
const fs = require('fs');

// Must match PUBLIC_KEY in crates/folia-bridge/src/updater.rs.
const EXPECTED_PUBLIC_KEY = Buffer.from('a30ac4c3c266b6bcd8f98d3d05457939ecc7fea167c6672ee4846462a9deff28', 'hex');
const ED25519_PKCS8_PREFIX = Buffer.from('302e020100300506032b657004220420', 'hex');

function loadPrivateKey(raw) {
  const trimmed = String(raw || '').trim();
  if (!trimmed) {
    throw new Error(
      'FOLIA_UPDATE_SIGNING_KEY is not set. Configure a base64-encoded 32-byte Ed25519 seed or PKCS#8 DER key in repository Secrets.',
    );
  }
  if (trimmed.includes('BEGIN PRIVATE KEY')) {
    return crypto.createPrivateKey(trimmed.replace(/\\n/g, '\n'));
  }
  if (/^[0-9a-fA-F]{64}$/.test(trimmed)) {
    const seed = Buffer.from(trimmed, 'hex');
    return crypto.createPrivateKey({
      key: Buffer.concat([ED25519_PKCS8_PREFIX, seed]),
      format: 'der',
      type: 'pkcs8',
    });
  }
  const der = Buffer.from(trimmed.replace(/\s+/g, ''), 'base64');
  if (der.length === 0) throw new Error('FOLIA_UPDATE_SIGNING_KEY is not valid Base64 or hex.');
  if (der.length === 32) {
    return crypto.createPrivateKey({
      key: Buffer.concat([ED25519_PKCS8_PREFIX, der]),
      format: 'der',
      type: 'pkcs8',
    });
  }
  return crypto.createPrivateKey({ key: der, format: 'der', type: 'pkcs8' });
}

function main() {
  const [manifestPath, signaturePath] = process.argv.slice(2);
  if (!manifestPath || !signaturePath) {
    throw new Error('Usage: signUpdateManifest.cjs <latest.json> <latest.json.sig>');
  }
  const privateKey = loadPrivateKey(process.env.FOLIA_UPDATE_SIGNING_KEY);
  if (privateKey.asymmetricKeyType !== 'ed25519') {
    throw new Error(`FOLIA_UPDATE_SIGNING_KEY must be an Ed25519 private key, got ${privateKey.asymmetricKeyType}.`);
  }
  const publicKey = crypto.createPublicKey(privateKey);
  const spki = publicKey.export({ format: 'der', type: 'spki' });
  const publicRaw = spki.subarray(spki.length - 32);
  if (!publicRaw.equals(EXPECTED_PUBLIC_KEY)) {
    throw new Error(
      `Signing key does not match PUBLIC_KEY in crates/folia-bridge/src/updater.rs (derived ${publicRaw.toString('hex')}). Update PUBLIC_KEY and the app build together when rotating keys.`,
    );
  }
  const payload = fs.readFileSync(manifestPath);
  const signature = crypto.sign(null, payload, privateKey);
  if (!crypto.verify(null, payload, publicKey, signature)) {
    throw new Error('Internal error: generated Ed25519 signature failed self-verification.');
  }
  fs.writeFileSync(signaturePath, `${signature.toString('base64')}\n`);
  console.log(`Signed ${manifestPath} -> ${signaturePath}`);
}

try {
  main();
} catch (error) {
  console.error(`signUpdateManifest: ${error instanceof Error ? error.message : String(error)}`);
  process.exit(1);
}
