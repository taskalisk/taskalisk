import React, { useState } from 'react'
import {
  FlaskConical,
  Bot,
  ChevronRight,
  GitPullRequest,
  Clock3,
  ArrowLeft,
  Layers3,
  CheckCircle2,
  PauseCircle,
  LockKeyhole,
  CircleDot,
  GitPullRequestDraft,
  PanelRightClose,
  SquareArrowOutUpRight,
  GitBranch,
  Waypoints,
  Activity,
  TriangleAlert,
  FileQuestion,
  ShieldAlert,
  CircleDashed,
  FileWarning,
  FolderOpen,
} from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { AiBadge } from 'ai-badge'
import { badgeDetails, issueLink } from './advice.mjs'
import { BacklogAbout, BacklogDetails } from './backlog'
import { findings } from './findings'
import { Separator } from '@/components/ui/separator'
import { Kbd } from '@/components/ui/kbd'
import {
  Select,
  SelectTrigger,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectValue,
} from '@/components/ui/select'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogDescription,
} from '@/components/ui/dialog'
import {
  Command,
  CommandInput,
  CommandItem,
  CommandGroup,
  CommandList,
  CommandEmpty,
  CommandShortcut,
} from '@/components/ui/command'
import {
  nodes,
  backlog,
  get,
  key,
  status,
  notes,
  roots,
  repository,
  batch,
  steps,
  artifact_hash,
  reason,
  proposal,
  data,
} from './layout'
export const icons = {
  invalid: FileWarning,
  unmodeled: FileQuestion,
  opaque: CircleDashed,
  untrusted: ShieldAlert,
  other: FolderOpen,
  open: CircleDot,
  active: Activity,
  review: GitPullRequest,
  blocked: LockKeyhole,
  parked: PauseCircle,
  wip: GitPullRequestDraft,
  done: CheckCircle2,
}
export function Status({ state, label = true }) {
  const I = icons[state]
  return (
    <span className={'state text-' + state}>
      <I size={15} strokeWidth={2.3} />
      {label && status[state][0]}
    </span>
  )
}
export function AdviceBadge({ id }) {
  const details = badgeDetails(data, id)
  return details ? <AiBadge {...details} /> : null
}
export function WarningIcon({ n }) {
  if (!n.warning) return null
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span className="issue-warning" role="img" aria-label={n.warning.title}>
          <TriangleAlert size={16} strokeWidth={2.4} aria-hidden="true" />
        </span>
      </TooltipTrigger>
      <TooltipContent>{n.warning.title}</TooltipContent>
    </Tooltip>
  )
}

function IssueWarning({ n }) {
  if (!n.warning) return null
  const dependents = n.children.map(get).filter((child) => !child.closed).map(key)
  const list = new Intl.ListFormat('en')
  return (
    <Alert className="issue-notice" role="note" aria-label={n.warning.title}>
      <TriangleAlert aria-hidden="true" />
      <AlertTitle>{n.warning.title}</AlertTitle>
      <AlertDescription>
        {n.warning.sections ? (
          <>
            Taskalisk found missing or empty sections. Check {list.format(n.warning.sections)}.
            This warning does not change scheduling.
          </>
        ) : (
          <>
            {n.untrusted
              ? 'Taskalisk excluded the issue content because it failed the trust check.'
              : 'Taskalisk found no issue-dag/2 block.'}{' '}
            It cannot dispatch this issue or show an estimate.
            {dependents.length > 0 && ' ' + key(n) + ' blocks ' + list.format(dependents) + ' until it closes.'}
            <span className="mt-2 block">
              {n.untrusted
                ? 'Review the issue’s trust status before planning work.'
                : 'Add the YAML front matter on GitHub, then rerun the plan.'}
            </span>
          </>
        )}
      </AlertDescription>
    </Alert>
  )
}

function Estimate({ n }) {
  if (n.closed || n.opaque || n.untrusted) return null
  const value = n.size != null ? n.size + 'h' : data.estimate.withPlan ? 'No estimate' : 'Not captured'
  const hint = data.estimate.withPlan ? 'Estimated effort' : 'Estimates require the matching plan.'
  return (
    <span className="estimate" title={hint}>
      <Clock3 size={14} aria-hidden="true" />
      <span className="sr-only">Estimated effort </span>{value}
    </span>
  )
}
function outbound(url) {
  return { href: url, target: '_blank', rel: 'noreferrer noopener' }
}
export function SelectMenu({ options, onChange, value, label, Icon, iconLabel }) {
  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger aria-label={label} className="picker">
        <Icon size={16} aria-label={iconLabel} />
        <SelectValue />
      </SelectTrigger>
      <SelectContent position="popper" sideOffset={5}>
        <SelectGroup>
          {options.map(([k, v]) => (
            <SelectItem value={k} key={k}>
              {k === 'agent' && <span className="option-ai">[AI] </span>}
              {v}
            </SelectItem>
          ))}
        </SelectGroup>
      </SelectContent>
    </Select>
  )
}
export function Picker({ open, setOpen, go, actions }) {
  const [q, setQ] = useState('')
  const query = q.toLowerCase().trim()
  const match = nodes.filter((n) =>
    [n.title, n.milestone, n.workstream, n.id, n.state, status[n.state][0],
      n.warning && 'warning ' + n.warning.title,
      n.findings?.map((f) => [findings[f.kind][0], ...f.refs].join(' ')).join(' ')]
      .join(' ')
      .toLowerCase()
      .includes(query),
  )
  const exact = (n) => Number(n.id === query || n.id.endsWith('#' + query.replace(/^#/, '')))
  match.sort((a, b) => exact(b) - exact(a))
  const choose = (fn) => {
    setOpen(false)
    setQ('')
    fn()
  }
  return (
    <Dialog
      open={open}
      onOpenChange={(v) => {
        setOpen(v)
        setQ('')
      }}
    >
      <DialogContent className="p-1! max-w-xl!" showCloseButton={false}>
        <DialogHeader className="sr-only">
          <DialogTitle>Find an issue or command</DialogTitle>
          <DialogDescription>{backlog ? 'Search open issues and findings.' : 'Search captured tasks and completed prerequisites.'}</DialogDescription>
        </DialogHeader>
        <Command shouldFilter={false}>
          <CommandInput
            autoFocus
            value={q}
            onValueChange={setQ}
            placeholder={'Search ' + nodes.length + ' issues or commands…'}
          />
          <CommandList className="max-h-[65vh]!">
            <CommandEmpty>No matching tasks or commands</CommandEmpty>
            <CommandGroup heading="Commands">
              {actions
                .filter(([name]) => name.toLowerCase().includes(query))
                .map(([name, fn, hint]) => (
                  <CommandItem value={name} key={name} onSelect={() => choose(fn)}>
                    <Waypoints />
                    {name}
                    <CommandShortcut>{hint}</CommandShortcut>
                  </CommandItem>
                ))}
            </CommandGroup>
            <CommandGroup
              heading={query ? match.length + ' matching issues' : 'Tasks and prerequisites'}
            >
              {match.map((n) => (
                <CommandItem key={n.id} value={n.id} onSelect={() => choose(() => go(n.id))}>
                  <Status state={n.state} label={false} />
                  <span className="mono">{key(n)}</span>
                  <WarningIcon n={n} />
                  <span className="truncate">{n.title}</span>
                </CommandItem>
              ))}
            </CommandGroup>
          </CommandList>
        </Command>
      </DialogContent>
    </Dialog>
  )
}
export function About({ open, setOpen }) {
  if (backlog) return <BacklogAbout open={open} setOpen={setOpen} />
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent className="about max-w-2xl!">
        <DialogHeader>
          <DialogTitle>Reading this snapshot</DialogTitle>
          <DialogDescription>
            {repository} · {nodes.length} captured issues
          </DialogDescription>
        </DialogHeader>
        <section>
          <h3>Snapshot scope</h3>
          <p>
            {roots.length
              ? 'Rooted at ' + roots.join(', ') + '. Other dependents may be outside this plan.'
              : 'This plan covers the repository and its captured dependencies.'} This offline snapshot only shows what Taskalisk compiled. Every edge comes from the declared
            graph. Suggested priorities add no edges. Run a new plan to check current progress.
          </p>
          <p className="mono">Artifact {artifact_hash}</p>
        </section>
        <section>
          <h3>How to read the graph</h3>
          <p>
            Arrows point from prerequisite to dependent. Dotted arrows leave completed issues. Cards use
            Taskalisk’s recorded states. Arrows stay within visible groups. Task details list all
            declared neighbors, including redundant and hidden links. Use Isolate connections to follow
            them across groups. A warning triangle marks an issue with missing front matter,
            a trust restriction or an incomplete description. Search for “warning” to find them.
          </p>
        </section>
        <section>
          <h3>Paths and priorities</h3>
          <p>
            Taskalisk supplies the critical path by task count and, when available, by estimated time. {reason}
          </p>
          <p>
            {data.estimate.withPlan
              ? data.estimate.known +
                'h of recorded effort across all open issues, with ' +
                data.estimate.missing +
                ' estimates missing.'
              : 'Estimates were unavailable in this graph. Include the matching plan for coverage.'} Effort excludes missing values. Taskalisk’s weighted profile assigns each missing estimate
            one hour. Neither measure predicts a finish date.
          </p>
          {steps.length > 0 && (
            <p>
              <Bot className="inline" size={17} aria-label="AI" /> {proposal.author} proposed this order to achieve the
              following objective. {proposal.objective} The proposal matches this snapshot. Live
              freshness and approval are unchecked.
            </p>
          )}
          <p>
            Wave 0 is the ranked frontier. Resource conflicts, opaque blockers and other checks can
            exclude a task from the dispatch batch. {batch
              ? 'This plan selected ' + batch.length + ' tasks.'
              : 'This graph was loaded without a plan batch.'}
          </p>
        </section>
        <section>
          <h3>Keyboard & navigation</h3>
          <p>
            <Kbd>/</Kbd> Search • <Kbd>Esc</Kbd> Commands • <Kbd>h j k l</Kbd> or arrows move between
            cards • <Kbd>Space</Kbd> then <Kbd>C</Kbd>, <Kbd>R</Kbd>, <Kbd>E</Kbd> or <Kbd>T</Kbd> opens
            the critical path, priorities, explorer or theme. Drag the canvas to pan. Use the zoom
            buttons or pinch to resize.
          </p>
        </section>
      </DialogContent>
    </Dialog>
  )
}
function Completion({ n, go }) {
  const [visible, toggle] = useState(false)
  const report = data.impact[n.id]
  if (!report) return null
  return (
    <section className="impact">
      <Button
        className="w-full"
        variant={visible ? 'secondary' : 'outline'}
        aria-expanded={visible}
        onClick={() => toggle(!visible)}
      >
        <FlaskConical />
        {visible ? 'Hide simulation' : 'What if I finish ' + key(n) + '?'}
      </Button>
      {visible && (
        <>
          <h3>Hypothetical completion</h3>
          <p>Taskalisk evaluated this task alone. No state changes or dispatch.</p>
          {report.items.map((item) => {
            const remaining = item.remaining_blockers
            const label = { unblocked: 'Dependency-ready', blocked: 'Still blocked', held: 'On hold' }[
              item.after_completion
            ]
            return (
              <div key={item.id} className="impact-row">
                <Button variant="link" onClick={() => go(item.id)}>
                  {key(get(item.id))}
                </Button>
                <strong>{label}</strong>
                {item.hold_reasons.length > 0 && <p>Hold · {item.hold_reasons.join(', ')}</p>}
                {remaining.observed > 0 && (
                  <p>
                    Still needs {remaining.items.map((id) => key(get(id))).join(', ')}
                    {remaining.truncated ? ' and more' : ''}
                  </p>
                )}
              </div>
            )
          })}
          {report.coverage !== 'complete' && <p>Other dependents may be outside this capture.</p>}
          {report.truncated && (
            <p>
              Showing {report.items.length} of {report.observed} captured dependents.
            </p>
          )}
        </>
      )}
    </section>
  )
}
function Related({ name, ids, go }) {
  if (!ids.length) return null
  return (
    <section className="relations">
      <h3>
        {name} <span className="mono">{ids.length}</span>
      </h3>
      {ids.map((id) => {
        const n = get(id)
        return (
          <Button key={id} variant="ghost" title={n.title} className="relation" onClick={() => go(id)}>
            <Status state={n.state} label={false} />
            <WarningIcon n={n} />
            <span className="text-left">
              <span className="mono">{key(n)}</span> {n.title}
            </span>
            <ChevronRight />
          </Button>
        )
      })}
    </section>
  )
}
export function Inspector({ n, showAdvice, go, focus, close, back, canBack, filterBy }) {
  const blocked = n.wait.length
  const advice = showAdvice && notes.get(n.id)
  return (
    <aside className="inspect" aria-label={backlog ? 'Issue details' : 'Task details'}>
      <div className="detail-top">
        <Button
          variant="ghost"
          size="icon-sm"
          disabled={!canBack}
          onClick={back}
          aria-label="Previous task"
        >
          <ArrowLeft />
        </Button>
        <strong>{backlog ? 'Issue details' : 'Task details'}</strong>
        <Button variant="ghost" size="icon-sm" onClick={close} aria-label="Hide details">
          <PanelRightClose />
        </Button>
      </div>
      <div className="detail-body" key={n.id}>
        <div className="detail-key">
          <span className="mono">{key(n)}</span>
          <Status state={n.state} />
          {!backlog && <Estimate n={n} />}
        </div>
        <h2>{n.title}</h2>
        {backlog ? <BacklogDetails n={n} go={go} filterBy={filterBy} /> : (
          <TaskDetails {...{ n, advice, blocked, go, focus }} />
        )}
      </div>
      <div className="detail-foot">
        <Button size="lg" asChild className="w-full">
          <a {...outbound(issueLink(n.id))}>
            Open issue on GitHub <SquareArrowOutUpRight data-icon="inline-end" />
          </a>
        </Button>
      </div>
    </aside>
  )
}

function TaskDetails({ n, advice, blocked, go, focus }) {
  return (
      <>
        <IssueWarning n={n} />
        {advice && (
          <div className="why">
            <div className="flex items-center gap-2 mb-2">
              <AdviceBadge id={n.id} />
              <h3>{proposal.author} · Step {advice.step}</h3>
            </div>
            {advice.why}
            <p>Goal · {proposal.objective}</p>
            <p className="mono">Matches {artifact_hash.slice(0, 10)} · live status unchecked</p>
          </div>
        )}
        {!n.opaque && !n.untrusted && <p>{status[n.state][1]}</p>}
        <div className="meta">
          <span>
            <Layers3 size={15} />
            {n.repo}
          </span>
          {n.wave != null && (
            <span>
              Wave {n.wave}
              {n.rank != null ? ' · Frontier rank ' + n.rank : ''}
            </span>
          )}
          {n.milestone && <span>Milestone · {n.milestone}</span>}
          {n.workstream && <span>Workstream · {n.workstream}</span>}
          {batch?.includes(n.id) && (
            <span className="text-open">
              <CheckCircle2 size={15} /> Selected in the compiled batch
            </span>
          )}
        </div>
        <Completion n={n} go={go} key={n.id} />
        <Separator />
        <Related name={blocked ? 'Blocked by' : 'Prerequisites'} ids={n.wait} go={go} />
        <Related name="Completed prerequisites" ids={n.parents.filter((id) => get(id).closed)} go={go} />
        <Related name="Dependents" ids={n.children} go={go} />
        {!n.opaque && !n.untrusted && !n.parents.length && !n.children.length && (
          <p className="subtle">No dependencies recorded.</p>
        )}
        {!!(n.parents.length + n.children.length) && (
          <Button variant="outline" className="w-full mt-3" onClick={() => focus(n.id)}>
            <GitBranch />
            Isolate connections
          </Button>
        )}
      </>
  )
}
