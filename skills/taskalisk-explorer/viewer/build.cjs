const fs = require('fs'),
  path = require('path')
// Maintainer-only rebuild from this skill's npm packages and vendored UI fragments.
const crypto = require('node:crypto')
const skillRoot = path.resolve(__dirname, '..')
const nm = path.join(skillRoot, 'node_modules')
const vendor = path.join(__dirname, 'vendor')
process.chdir(__dirname)
const esbuild = require(path.join(nm, 'esbuild'))
const tw = require(path.join(nm, '@tailwindcss/node/dist/index.js'))
const { Scanner } = require(path.join(nm, '@tailwindcss/oxide'))
const read = (f) => fs.readFileSync(f, 'utf8')
const posix = (f) => f.split(path.sep).join('/')
const alias = {
  '@/components/ui': path.join(vendor, 'components/ui'),
  '@/vendor': vendor,
  '@/components/theme-provider': path.join(vendor, 'theme-provider.tsx'),
  'theme-switch': path.join(vendor, 'theme-switch.tsx'),
  'ai-badge': path.join(vendor, 'ai-badge.tsx'),
}
async function main() {
  const result = await esbuild.build({
    entryPoints: ['app.jsx'],
    bundle: true,
    minify: true,
    metafile: true,
    jsx: 'automatic',
    nodePaths: [nm],
    alias,
    define: { 'process.env.NODE_ENV': '"production"' },
    write: false,
    target: 'es2022',
    legalComments: 'inline',
  })
  const files = Object.keys(result.metafile.inputs).filter(
    (f) => !posix(f).includes('node_modules') && /\.([tj]sx|js)$/.test(f),
  )
  const scanner = new Scanner({ sources: [] })
  const candidates = scanner.scanFiles(files.map((f) => ({ content: read(f), extension: 'tsx' })))
  const base = read(path.join(vendor, 'index.css'))
    .split('/* theme-book')[0]
    .replace(/^@import "@fontsource.*\n/gm, '')
  const compiler = await tw.compile('@layer ui-sdk;\n' + base, { base: skillRoot, onDependency() {} })
  const core = compiler.build(candidates)
  const fonts = ['geist', 'geist-mono']
    .map(
      (f, i) =>
        '@font-face{font-family:"' +
        (i ? 'Geist Mono' : 'Geist Variable') +
        '";font-weight:100 900;font-display:swap;src:url(data:font/woff2;base64,' +
        fs
          .readFileSync(
            path.join(nm, '@fontsource-variable', f, 'files', f + '-latin-wght-normal.woff2'),
          )
          .toString('base64') +
        ') format("woff2")}',
    )
    .join('\n')
  const css = core + '\n' + fonts + '\n' + read('theme.css') + '\n' + read('viewer.css')
  const licenses = new Set([
    read(path.join(vendor, 'LICENSE-shadcn-registry')),
    read(path.join(vendor, 'LICENSE-bijou')),
    read(path.join(nm, '@fontsource-variable/geist/LICENSE')),
    read(path.join(nm, '@fontsource-variable/geist-mono/LICENSE')),
  ])
  for (const f of Object.keys(result.metafile.inputs)) {
    const normalized = posix(f)
    if (!normalized.includes('/node_modules/')) continue
    const pkg = normalized.split('/node_modules/').at(-1).split('/')
    const folder = path.join(
      normalized.slice(0, normalized.lastIndexOf('/node_modules/') + '/node_modules/'.length),
      ...pkg.slice(0, pkg[0].startsWith('@') ? 2 : 1),
    )
    for (const name of ['LICENSE', 'LICENSE.md', 'LICENSE.txt', 'LICENSE-MIT', 'LICENSE-MIT.txt'])
      if (fs.existsSync(path.join(folder, name))) {
        licenses.add(read(path.join(folder, name)))
        break
      }
  }
  const script = result.outputFiles[0].text.replace(/^[ \t]+$/gm, '').replace(/<\/script/gi, '<\\/script')
  const hash = crypto.createHash('sha256').update(script.replace(/\r\n?/g, '\n')).digest('base64')
  const page =
    '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="color-scheme" content="light dark"><meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'sha256-' +
    hash +
    "'; style-src 'unsafe-inline'; img-src data:; font-src data:; base-uri 'none'; form-action 'none'\"><title>Taskalisk explorer</title><link rel=\"icon\" href=\"data:,\"><style>" +
    css +
    '</style></head><body><div id="root"></div><script id="task-data" type="application/json">__TASKALISK_GRAPH_JSON__</script><script>' +
    script +
    '</script></body></html>\n<!-- Bundled open source licenses\n' +
    [...licenses].join('\n\n').replaceAll('--', '- -').replace(/\r\n?/g, '\n').replace(/[ \t]+$/gm, '') +
    '\n-->\n'
  fs.writeFileSync(path.join(skillRoot, 'assets', 'viewer.html'), page)
}
main().catch((err) => {
  console.error(
    JSON.stringify({
      _schema: { id: 'taskalisk_explorer.result', version: '1.0.0' },
      kind: 'error',
      message: err.message,
    }),
  )
  process.exitCode = 1
})
