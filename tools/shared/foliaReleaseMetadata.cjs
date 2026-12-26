// Shared release metadata validation for the Android release workflows.
const SEMVER = /^(\d+)\.(\d+)\.(\d+)$/;
const STABLE_TAG = /^v?(\d+)\.(\d+)\.(\d+)$/;

function parseVersion(version) {
  const match = SEMVER.exec(String(version || '').trim());
  return match ? match.slice(1).map(Number) : null;
}

function compareVersions(left, right) {
  for (let i = 0; i < 3; i += 1) {
    if (left[i] !== right[i]) return left[i] > right[i] ? 1 : -1;
  }
  return 0;
}

function stableVersionCode(version) {
  const parts = parseVersion(version);
  if (!parts) return null;
  return parts[0] * 1_000_000 + parts[1] * 10_000 + parts[2] * 100 + 99;
}

function prereleaseVersionCode(version) {
  const match = /^(\d+)\.(\d+)\.(\d+)-[A-Za-z0-9.-]*?(\d+)$/.exec(String(version || '').trim());
  if (!match) return null;
  const stage = Math.min(98, Math.max(1, Number(match[4])));
  return Number(match[1]) * 1_000_000 + Number(match[2]) * 10_000 + Number(match[3]) * 100 + stage;
}

function versionCode(version) {
  return stableVersionCode(version) ?? prereleaseVersionCode(version);
}

function findRelease(releases, tag) {
  return (releases || []).find((release) => release.tag_name === tag) || null;
}

function latestStableVersion(releases) {
  const stable = (releases || [])
    .filter((release) => !release.draft && !release.prerelease && STABLE_TAG.test(release.tag_name || ''))
    .map((release) => STABLE_TAG.exec(release.tag_name).slice(1).map(Number));
  return stable.reduce((best, current) => (!best || compareVersions(current, best) > 0 ? current : best), null);
}

function validateRealecoReleaseMetadata({ commitMessage, releaseFileContent }) {
  const expected = String(releaseFileContent || '').trim();
  if (!SEMVER.test(expected)) {
    throw new Error(`folia-release must contain a plain A.B.C version, got: ${expected}`);
  }
  if (String(commitMessage || '').trim() !== `release: v${expected}`) {
    throw new Error(`commit message must be exactly "release: v${expected}"`);
  }
  return expected;
}

function validateStableRelease({ version, releases, allowLowerThanPublished = false }) {
  const target = String(version || '').trim();
  const parts = parseVersion(target);
  if (!parts) throw new Error(`Version must be a plain A.B.C version, got: ${target}`);
  const tag = `v${target}`;
  const existing = findRelease(releases, tag);
  if (existing && !existing.draft && !existing.prerelease) {
    const result = { version: target, tag, version_valid: true, should_build: false };
    process.stdout.write(`version=${result.version}\ntag=${result.tag}\nshould_build=false\n`);
    return result;
  }
  if (existing && !existing.draft) {
    throw new Error(`v${target} already exists as a pre-release; Realeco tags must be stable releases.`);
  }
  const latest = latestStableVersion(releases);
  if (!allowLowerThanPublished && latest && compareVersions(parts, latest) <= 0) {
    throw new Error(`Realeco version ${target} must be higher than published v${latest.join('.')}.`);
  }
  const result = { version: target, tag, version_valid: true, should_build: true };
  process.stdout.write(`version=${result.version}\ntag=${result.tag}\nshould_build=true\n`);
  return result;
}

module.exports = {
  parseVersion,
  compareVersions,
  stableVersionCode,
  prereleaseVersionCode,
  versionCode,
  findRelease,
  latestStableVersion,
  validateRealecoReleaseMetadata,
  validateStableRelease,
};
