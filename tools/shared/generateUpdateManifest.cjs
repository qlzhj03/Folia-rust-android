// Generates latest.json matching crates/folia-bridge/src/updater.rs's manifest schema.
'use strict';

const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 1) {
    const key = argv[i];
    if (!key.startsWith('--')) throw new Error(`Unexpected argument: ${key}`);
    const value = argv[i + 1];
    if (value === undefined || value.startsWith('--')) throw new Error(`Missing value for ${key}`);
    args[key.slice(2)] = value;
    i += 1;
  }
  return args;
}

function walkFiles(dir) {
  const files = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) files.push(...walkFiles(full));
    else if (entry.isFile()) files.push(full);
  }
  return files;
}

function sha256File(filePath) {
  const hash = crypto.createHash('sha256');
  hash.update(fs.readFileSync(filePath));
  return hash.digest('hex');
}

function main() {
  const args = parseArgs(process.argv.slice(2));
  for (const required of ['version', 'tag', 'repository', 'artifacts-dir', 'notes-file', 'output']) {
    if (!args[required]) throw new Error(`Missing required --${required}`);
  }

  const version = args.version;
  const tag = args.tag;
  const repository = args.repository;
  const artifactsDir = args['artifacts-dir'];
  const notesFile = args['notes-file'];
  const output = args.output;

  const files = walkFiles(artifactsDir);
  const targets = {};
  const targetAbis = {
    'android-arm64': 'arm64_v8a',
    'android-x86_64': 'x86_64',
  };
  for (const [targetId, abi] of Object.entries(targetAbis)) {
    const fileName = `Folia-Android-${version}-${abi}.apk`;
    const match = files.find((file) => path.basename(file) === fileName);
    if (!match) throw new Error(`Missing release artifact for ${targetId}: ${fileName}`);
    const url = `https://github.com/${repository}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(fileName)}`;
    targets[targetId] = {
      url,
      sha256: sha256File(match),
      size: fs.statSync(match).size,
    };
  }

  const notes = fs.readFileSync(notesFile, 'utf8').trim();
  if (!notes) throw new Error(`Release notes file is empty: ${notesFile}`);
  const publishedAt = new Date().toISOString().replace(/\.\d{3}Z$/, 'Z');
  const manifest = {
    version,
    published_at: publishedAt,
    notes: {
      'zh-CN': notes,
      en: notes,
    },
    targets,
  };

  fs.mkdirSync(path.dirname(output), { recursive: true });
  fs.writeFileSync(output, `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`Generated ${output} for ${version} (${tag})`);
}

try {
  main();
} catch (error) {
  console.error(`generateUpdateManifest: ${error instanceof Error ? error.message : String(error)}`);
  process.exit(1);
}
