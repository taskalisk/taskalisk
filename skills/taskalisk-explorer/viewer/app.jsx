import React, { useState, useEffect, useLayoutEffect, useMemo, useRef } from 'react'
import { createRoot } from 'react-dom/client'
import { ThemeProvider } from '@/components/theme-provider'
import { ThemeSwitch } from 'theme-switch'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Kbd } from '@/components/ui/kbd'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { TooltipProvider } from '@/components/ui/tooltip'
import { Separator } from '@/components/ui/separator'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import {
  Waypoints,
  Search,
  Route,
  Bot,
  PanelRightOpen,
  Minus,
  Plus,
  Scan,
  Layers,
  Filter,
  Info,
  Network,
  CheckCircle2,
  ArrowRight,
  Focus,
  ListOrdered,
  TriangleAlert,
  Inbox,
  ListFilter,
} from 'lucide-react'
import {
  nodes,
  backlog,
  lanesFor,
  key,
  get,
  connections,
  status,
  choices,
  WIDTH,
  W,
  H,
  repository,
  roots,
  artifact_hash,
  weighted_critical_path,
  batch,
} from './layout'
import { Status, Inspector, Picker, SelectMenu, About, AdviceBadge, WarningIcon } from './ui'
import { findingOptions } from './findings'
const initial = { mode: 'explore', scope: '', grouping: backlog ? 'diagnosis' : 'network', filter: '', done: false }
const entry = !backlog && location.hash === '#plan' ? { ...initial, mode: 'recommend' } : initial
const linkedTask = get(repository + location.hash)
const entryId = linkedTask && !linkedTask.closed ? linkedTask.id : null
const diagnostics = backlog ? findingOptions(nodes) : []
const names = backlog ? [['diagnosis', 'Issue type'], ['milestone', 'Milestone']] : [
  ['network', 'Network'],
  ['repository', 'Repository'],
  ...(nodes.some((n) => n.workstream) ? [['work', 'Workstream']] : []),
  ['milestone', 'Milestone'],
  ['status', 'Status'],
  ['depth', 'Wave'],
]
const modes = [
  backlog ? ['explore', 'Backlog', Inbox] : ['explore', 'Explore', Network],
  ['critical', 'Critical path', Route],
  ['recommend', 'Plan', ListOrdered],
]
const narrow = () => window.innerWidth < 930
function Diagram({ layout, sel, choose, mode, openLane, viewport, go, zoomBy, zoom, reset, scale }) {
  const svg = useRef(null),
    drag = useRef(null)
  const [hover, setHover] = useState(null)
  useEffect(() => setHover(null), [layout])
  useLayoutEffect(() => {
    connections(svg.current, layout, hover ?? sel, mode)
  }, [layout, sel, hover, mode])
  useEffect(() => {
    const el = viewport.current
    function wheel(e) {
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault()
        zoomBy(e.deltaY < 0 ? 1.09 : 1 / 1.09)
      }
    }
    el.addEventListener('wheel', wheel, { passive: false })
    return () => el.removeEventListener('wheel', wheel)
  })
  const width = layout.width * scale,
    height = layout.height * scale + 44
  function start(e) {
    if (e.pointerType === 'touch' || e.button || e.target.closest('button')) return
    const el = viewport.current
    drag.current = [e.clientX, e.clientY, el.scrollLeft, el.scrollTop]
    el.setPointerCapture(e.pointerId)
    el.classList.add('grabbing')
  }
  function move(e) {
    if (drag.current) {
      const [x, y, l, t] = drag.current
      viewport.current.scrollTo(l + x - e.clientX, t + y - e.clientY)
    }
  }
  function end() {
    drag.current = null
    viewport.current.classList.remove('grabbing')
  }
  return (
    <div className="stage">
      <div
        className="viewport"
        ref={viewport}
        onPointerDown={start}
        onPointerMove={move}
        onLostPointerCapture={end}
        onPointerCancel={end}
        onPointerUp={end}
      >
        <div className="bounds" style={{ width, height }}>
          <div
            className="plane"
            style={{ width: layout.width, height: layout.height, transform:'scale(' + scale + ')' }}
          >
            <svg
              ref={svg}
              width={layout.width}
              height={layout.height}
              aria-hidden="true"
              className="links"
            />
            {layout.lanes.map((l, i) => (
              <section key={l.name} className="lane" style={{ top: l.y, height: l.height }}>
                <div className="laneHeading">
                  <span className="number mono">{String(i + 1).padStart(2, '0')}</span>
                  <h2 title={l.name}>{l.name}</h2>
                  <span className="count mono">{l.list.length}</span>
                  <span className="rule" />
                  {mode === 'explore' && (
                    <Button
                      variant="ghost"
                      title={'Focus ' + l.name}
                      aria-label={'Focus ' + l.name}
                      onClick={() => openLane(l.name)}
                      size="icon-sm"
                    >
                      <Focus />
                    </Button>
                  )}
                </div>
                {l.desc && <p className="description">{l.desc}</p>}
              </section>
            ))}
            {layout.points.map(({ n, x, y }, ordinal) => {
              const selected = n.id === sel
              const warning = n.warning ? ' · Warning · ' + n.warning.title : ''
              return (
                <Button
                  key={n.id}
                  data-issue={n.id}
                  variant="outline"
                  aria-label={key(n) + ' ' + n.title + ' · ' + status[n.state][0] + warning}
                  aria-pressed={selected}
                  className={'node node-' + n.state + (selected ? ' current' : '')}
                  style={{ left: x, top: y, width: layout.cardWidth ?? W, height: layout.cardHeight ?? H }}
                  onMouseEnter={() => setHover(n.id)}
                  onMouseLeave={() => setHover(null)}
                  onClick={() => choose(n.id)}
                  title={n.title + (warning || ' — ' + status[n.state][1])}
                >
                  <span className="node-top">
                    <WarningIcon n={n} />
                    <span className="mono" title={n.id}>
                      {mode === 'recommend' ? String(ordinal + 1) + ' · ' : ''}
                      {key(n)}
                    </span>
                    <Status state={n.state} />
                  </span>
                  <span className="node-name">{n.title}</span>
                </Button>
              )
            })}
          </div>
        </div>
      </div>
      <div className="zoom" role="group" aria-label="Zoom and fit">
        <Button variant="ghost" size="icon" aria-label="Zoom out" onClick={() => zoomBy(1 / 1.18)}>
          <Minus />
        </Button>
        <Button
          variant="ghost"
          className="percent mono"
          onClick={() => zoomBy(1 / scale)}
          title="Actual size"
        >
          {Math.round(scale * 100)}%
        </Button>
        <Button variant="ghost" size="icon" aria-label="Zoom in" onClick={() => zoomBy(1.18)}>
          <Plus />
        </Button>
        <Separator orientation="vertical" />
        <Button
          variant="ghost"
          aria-label="Fit width"
          title="Fit width and return to start"
          size="icon"
          onClick={reset}
        >
          <Scan />
        </Button>
      </div>
      {!layout.count && (
        <div className="empty">
          {!nodes.length
            ? backlog ? 'No open issues in this capture.' : 'This plan contains no tasks.'
            : mode === 'recommend'
              ? 'No tasks selected in this plan.'
              : mode === 'critical'
                ? 'No critical path recorded.'
                : 'No issues match these filters.'}
          {!!nodes.length && mode === 'explore' && (
            <Button onClick={() => openLane('')}>Reset filters</Button>
          )}
        </div>
      )}
    </div>
  )
}
function App() {
  const [config, setConfig] = useState(entry)
  const { mode, scope, grouping, filter, done } = config
  const agentPlan = mode === 'recommend' && (scope || choices[0][0]) === 'agent'
  const [sel, setSel] = useState(() => entryId ?? lanesFor(entry).points[0]?.n.id),
    [trail, setTrail] = useState([])
  const [info, showInfo] = useState(() => !!entryId || !narrow()),
    [about, setAbout] = useState(false),
    [palette, setPalette] = useState(false),
    [theme, setTheme] = useState(false)
  const [leader, setLeader] = useState(false),
    [factor, zoom] = useState(1),
    [size, setSize] = useState(0)
  const viewport = useRef(null),
    pending = useRef(entryId ?? 'start'),
    timer = useRef()
  const layout = useMemo(() => lanesFor(config, size), [config, size])
  const allLanes = useMemo(() => lanesFor({ ...config, scope: '', filter: '' }).lanes, [config])
  const scale = backlog ? factor : Math.max(
    0.22,
    Math.min(2.5, Math.max(0.81, Math.min(1.5, (size - 14) / WIDTH)) * factor),
  )
  const selected = layout.points.some((p) => p.n.id === sel) ? get(sel) : null
  const change = (next) => {
    pending.current = 'start'
    zoom(1)
    setConfig(next)
  }
  function select(id, reveal = true, remember = true) {
    if (!id) return
    if (remember && sel && id !== sel) setTrail((t) => [...t.slice(-39), sel])
    setSel(id)
    showInfo(true)
    if (reveal) {
      pending.current = id
      if (id === sel)
        requestAnimationFrame(() =>
          viewport.current
            ?.querySelector('[data-issue="' + id + '"]')
            ?.scrollIntoView({ block:'center', inline:'center' }),
        )
    }
  }
  function go(id, remember = true) {
    const n = get(id)
    if (!layout.points.some((p) => p.n.id === id)) {
      change({ ...initial, done: n.closed })
    }
    select(id, true, remember)
  }
  function isolate(id) {
    change({ ...initial, mode: 'focus', focus: id })
    if (narrow()) showInfo(false)
  }
  function navigate(mode, scope = '') {
    const next = { ...initial, mode, scope }
    change(next)
    const id = lanesFor(next).points[0]?.n.id
    select(id, false)
    if (narrow()) showInfo(false)
  }
  function explore(delta) {
    const next = { ...config, ...delta }
    change(next)
    const visible = lanesFor(next).points
    if (backlog || !visible.some((p) => p.n.id === sel)) setSel(visible[0]?.n.id)
    if (narrow()) showInfo(false)
  }
  function filterBy(kind) {
    explore({ finding: kind === 'all' ? '' : kind, filter: '', scope: '' })
  }
  function openLane(name) {
    if (backlog && !name) return filterBy('all')
    explore({ scope: scope === name ? '' : name, filter: '' })
  }
  useLayoutEffect(() => {
    const el = viewport.current
    const ro = new ResizeObserver(() => setSize(el.clientWidth))
    ro.observe(el)
    setSize(el.clientWidth)
    return () => ro.disconnect()
  }, [])
  useLayoutEffect(() => {
    const el = viewport.current
    if (!el || !size) return
    const target = pending.current
    if (target === 'start') el.scrollTo(0, 0)
    else if (target) {
      const p = layout.points.find((p) => p.n.id === target)
      if (p)
        el.scrollTo(
          Math.max(0, (p.x + (layout.cardWidth ?? W) / 2) * scale - el.clientWidth / 2),
          Math.max(0, (p.y + (layout.cardHeight ?? H) / 2) * scale - el.clientHeight / 2),
        )
    }
    pending.current = null
  }, [layout, sel, scale, size, info])
  function zoomBy(by) {
    const el = viewport.current
    const next = Math.max(0.22, Math.min(2.5, scale * by))
    const ratio = next / scale
    const x = (el.scrollLeft + el.clientWidth / 2) * ratio - el.clientWidth / 2
    const y = (el.scrollTop + el.clientHeight / 2) * ratio - el.clientHeight / 2
    zoom(factor * ratio)
    requestAnimationFrame(() => el.scrollTo(x, y))
  }
  function step(direction) {
    const s = layout.points.find((p) => p.n.id === sel)
    if (!s) return
    const costs = layout.points
      .map((p) => {
        const dx = p.x - s.x,
          dy = p.y - s.y
        const along = { h: -dx, l: dx, j: dy, k: -dy }[direction]
        const cross = Math.abs('hl'.includes(direction) ? dy : dx)
        return [p, along > 2 ? along + cross * 1.3 : Infinity]
      })
      .filter(([, d]) => isFinite(d))
      .sort((a, b) => a[1] - b[1])
    if (costs[0]) {
      const n = costs[0][0].n
      select(n.id, true)
      requestAnimationFrame(() =>
        viewport.current.querySelector('[data-issue="' + n.id + '"]')?.focus({ preventScroll: true }),
      )
    }
  }
  const actions = [
    [backlog ? 'All open issues' : 'Explore tasks', () => navigate('explore'), 'Space E'],
    ...backlog ? [] : [
      ['Critical path', () => navigate('critical'), 'Space C'],
      ['Plan', () => navigate('recommend'), 'Space R'],
    ],
    ['Theme', () => setTheme(true), 'Space T'],
    ['About this snapshot', () => setAbout(true), 'Space I'],
  ]
  useEffect(() => {
    function onkey(e) {
      if (
        e.ctrlKey ||
        e.altKey ||
        e.metaKey ||
        palette ||
        about ||
        theme ||
        document.querySelector('[role=listbox][data-state=open], [role=dialog]')
      )
        return
      if (e.key === 'Escape' && info && narrow()) {
        showInfo(false)
        return
      }
      if (['Escape', '/'].includes(e.key)) {
        e.stopPropagation()
        e.preventDefault()
        setPalette(true)
        return
      }
      if (leader) {
        setLeader(false)
        const a = actions.find((a) => a[2].endsWith(' ' + e.key.toUpperCase()))
        if (a) {
          e.preventDefault()
          a[1]()
        }
        return
      }
      if (e.key === ' ' && (!e.target.closest('button,a,summary') || e.target.closest('.node'))) {
        e.preventDefault()
        setLeader(true)
        clearTimeout(timer.current)
        timer.current = setTimeout(() => setLeader(false), 1800)
        return
      }
      const dir = { ArrowLeft: 'h', ArrowRight: 'l', ArrowDown: 'j', ArrowUp: 'k' }[e.key] || e.key
      if (
        ['h', 'j', 'k', 'l'].includes(dir) &&
        (!e.target.closest('[role=group]') || e.key.length === 1)
      ) {
        e.preventDefault()
        step(dir)
      }
    }
    window.addEventListener('keydown', onkey, true)
    return () => window.removeEventListener('keydown', onkey, true)
  })
  const visibleStates = [...new Set(allLanes.flatMap((l) => l.list.map((n) => n.state)))]
  const pool = allLanes.filter((l) => !scope || l.name === scope).flatMap((l) => l.list)
  const opt = allLanes.map((l) => [l.name, l.name + '  ·  ' + l.list.length])
  return (
    <div className={backlog ? 'app backlog' : 'app'}>
      <header className="top">
        <div className="identity">
          <span className="brand">
            <Waypoints size={25} strokeWidth={2.25} />
          </span>
          <div>
            <h1 title={repository}>
              {repository.split('/')[1]} <span>/</span> Taskalisk
            </h1>
            <p className="subtle">{repository} · {backlog ? nodes.length + ' open issues'
              : roots.length ? nodes.length + ' issues in scope' : 'Dependency explorer'}</p>
          </div>
        </div>
        <Button
          variant="outline"
          onClick={() => setPalette(true)}
          className="find"
          aria-label="Search issues"
        >
          <Search />
          <span>Find an issue…</span>
          <Kbd>/</Kbd>
        </Button>
        <div className="snapshot">
          {!backlog && <span className="mono">{artifact_hash.slice(0, 10)}</span>}
          <Button
            variant="ghost"
            size="sm"
            onClick={() => setAbout(true)}
            title="Data sources and graph limitations"
          >
            {backlog ? <TriangleAlert /> : <Info />}
            {backlog ? 'Compilation failed' : roots.length === 1 ? 'Rooted at #' + roots[0].split('#')[1]
              : roots.length ? 'Rooted plan' : 'Snapshot'}
          </Button>
        </div>
        <ThemeSwitch open={theme} onOpenChange={setTheme} keys={['Space', 'T']} />
      </header>
      <div className="controls">
        <ToggleGroup
          type="single"
          aria-label="Path view"
          value={mode === 'focus' ? '' : mode}
          className="modes"
          spacing={1}
          onValueChange={(v) => {
            if (v) navigate(v)
          }}
        >
          {modes.map(([k, name, I]) => (
            <ToggleGroupItem key={k} aria-label={name} value={k}
              disabled={backlog && k !== 'explore'}>
              <I data-icon="inline-start" />
              <span>{name}</span>
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        {mode === 'explore' ? (
          <div className="scope">
            {backlog && <SelectMenu
              label="Filter findings"
              Icon={ListFilter}
              value={config.finding || 'all'}
              options={diagnostics}
              onChange={filterBy}
            />}
            <SelectMenu
              label="Group by"
              Icon={Layers}
              value={grouping}
              onChange={(g) => explore({ grouping: g, filter: '', scope: '', done })}
              options={names}
            />
            <SelectMenu
              label="Show group"
              Icon={Filter}
              value={scope ? 'lane:' + scope : 'all'}
              options={[['all', 'All groups'], ...opt.map(([k, v]) => ['lane:' + k, v])]}
              onChange={(g) => explore({ scope: g === 'all' ? '' : g.slice(5), filter: '' })}
            />
            {nodes.some((n) => n.closed) && (
              <Button
                variant={done ? 'secondary' : 'outline'}
                aria-pressed={done}
                className="completed"
                aria-label={done ? 'Hide completed' : 'Show completed'}
                onClick={() => explore({ done: !done, scope: '', filter: '' })}
              >
                <CheckCircle2 />
                {done ? 'Hide completed' : 'Show completed'}
              </Button>
            )}
          </div>
        ) : mode === 'recommend' ? (
          <SelectMenu
            label="Plan source"
            Icon={agentPlan ? Bot : ListOrdered}
            iconLabel={agentPlan ? 'AI' : undefined}
            value={scope || choices[0][0]}
            options={choices}
            onChange={(g) => navigate('recommend', g)}
          />
        ) : mode === 'critical' && weighted_critical_path?.length ? (
          <SelectMenu
            label="Path measure"
            Icon={Route}
            value={scope || 'tasks'}
            onChange={(g) => navigate('critical', g === 'tasks' ? '' : g)}
            options={[
              ['tasks', 'Task count'],
              ['weighted', 'Estimated time'],
            ]}
          />
        ) : (
          <span className="subtle contextual">
            {mode === 'focus' ? 'Selected task and its dependencies' : 'Compiled critical path'}
          </span>
        )}
        {!info && selected && (
          <Button
            className="reopen"
            variant="outline"
            onClick={() => showInfo(true)}
            aria-label="Show details"
            size="icon"
          >
            <PanelRightOpen />
          </Button>
        )}
      </div>
      <div className="workspace">
        <main>
          <div className="legend">
            {mode === 'explore' ? (
              <>
                {Object.keys(status)
                  .filter((s) => visibleStates.includes(s) && pool.some((n) => n.state === s))
                  .map((s) => {
                    const num = pool.filter((n) => n.state === s).length
                    return (
                      <Button
                        className="legendItem"
                        key={s}
                        variant={filter === s ? 'secondary' : 'ghost'}
                        aria-pressed={s === filter}
                        title={status[s][1]}
                        onClick={() => explore({ filter: filter === s ? '' : s })}
                      >
                        <Status state={s} />
                        <span className="mono">{num}</span>
                      </Button>
                    )
                  })}
                {(filter || (backlog && (scope || config.finding))) && (
                  <Button variant="link" size="sm" onClick={() => backlog ? filterBy('all') : explore({ filter: '' })}>
                    Clear
                  </Button>
                )}
              </>
            ) : (
              <>
                {agentPlan ? (
                  <AdviceBadge />
                ) : (
                  <Badge variant="secondary">{mode === 'focus' ? 'Focused view' : 'Taskalisk'}</Badge>
                )}
                <span className="subtle">
                  {mode === 'critical'
                    ? scope === 'weighted'
                      ? 'By estimated time'
                      : 'By task count'
                    : mode === 'focus'
                      ? 'All captured ancestors and descendants'
                      : agentPlan
                        ? 'Matches this snapshot · live status unchecked'
                        : (scope || choices[0][0]) === 'batch'
                          ? 'Selected by the plan'
                          : 'Planning rank · check dispatch separately'}
                </span>
              </>
            )}
          </div>
          <Diagram
            {...{ layout, mode, sel, scale, go, zoomBy, zoom, viewport, openLane }}
            choose={(id) => select(id, false)}
            reset={() => {
              zoom(backlog ? 1 :
                Math.min(
                  1,
                  (size - 14) / layout.width / Math.max(0.81, Math.min(1.5, (size - 14) / WIDTH)),
                ),
              )
              viewport.current.scrollTo(0, 0)
            }}
          />
          <footer>
            <span>{backlog ? layout.count + ' of ' + nodes.length + ' issues' : layout.count + ' nodes'}</span>
            <span className="direction">
              {backlog ? 'Scheduling unavailable' : mode === 'recommend' ? (
                'In listed order'
              ) : (
                <>
                  Declared prerequisite <ArrowRight size={16} /> dependent
                </>
              )}
            </span>
            <div className="hints">
              {leader ? (
                <>
                  {backlog ? <><Kbd>E</Kbd> All issues</> : <><Kbd>E</Kbd> Explore <Kbd>C</Kbd> Critical <Kbd>R</Kbd> Priorities</>} <Kbd>T</Kbd> Theme
                </>
              ) : (
                <>
                  <Kbd>h j k l</Kbd> Move <Kbd>Space</Kbd> Shortcuts <Kbd>Esc</Kbd> Commands
                </>
              )}
            </div>
            <Button
              onClick={() => setAbout(true)}
              variant="ghost"
              size="icon-sm"
              aria-label="About this snapshot"
            >
              <Info />
            </Button>
          </footer>
        </main>
        {info && selected && (
          <>
            <div className="scrim" onClick={() => showInfo(false)} />
            <Inspector
              n={selected}
              filterBy={filterBy}
              showAdvice={mode !== 'recommend' || agentPlan}
              go={go}
              focus={isolate}
              canBack={trail.length > 0}
              back={() => {
                setTrail(trail.slice(0, -1))
                go(trail.at(-1), false)
              }}
              close={() => showInfo(false)}
            />
          </>
        )}
      </div>
      <Picker open={palette} setOpen={setPalette} go={go} actions={actions} />
      <About open={about} setOpen={setAbout} />
    </div>
  )
}
document.title = repository + (backlog ? ' · Taskalisk backlog' : ' · Taskalisk explorer')
const root = createRoot(document.getElementById('root'))
root.render(
  <ThemeProvider storageKey="taskalisk-explorer-theme" defaultTheme="system">
    <TooltipProvider>
      <React.Suspense
        fallback={
          <>
            <Skeleton className="h-16" />
            <Spinner />
          </>
        }
      >
        <App />
      </React.Suspense>
    </TooltipProvider>
  </ThemeProvider>,
)
