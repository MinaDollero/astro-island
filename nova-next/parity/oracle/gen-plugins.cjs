// References for nova-services::plugins: what check_bundle makes of the built-in Tasks plugin
// and of tampered copies (a bad id, a changed byte, an unknown kind). The expected manifest is
// the clean one check_bundle returns for a "tasks" bundle; everything else is refused (null).
//   node nova-next/parity/oracle/gen-plugins.cjs
const fs = require('fs');
const path = require('path');

const bundle = JSON.parse(fs.readFileSync(path.join(__dirname, '..', '..', 'plugins', 'tasks.nvp'), 'utf8'));
const clone = (x) => JSON.parse(JSON.stringify(x));
const m = bundle.manifest;
const accepted = { id: m.id, kind: m.kind, version: m.version, name: m.name, description: m.description, settings: m.settings };

const badId = clone(bundle); badId.manifest.id = 'Tasks!';
const tampered = clone(bundle); tampered.manifest.name += '!';
const unknownKind = clone(bundle); unknownKind.manifest.kind = 'script';

const out = {
  real: { bundle, manifest: accepted },
  badId: { bundle: badId, manifest: null },
  tampered: { bundle: tampered, manifest: null },
  unknownKind: { bundle: unknownKind, manifest: null },
};
fs.writeFileSync(path.join(__dirname, '..', 'fixtures', 'plugins.json'), JSON.stringify(out));
console.log(Object.entries(out).map(([k, v]) => `${k}: ${v.manifest ? 'accepted' : 'refused'}`).join(', '));
