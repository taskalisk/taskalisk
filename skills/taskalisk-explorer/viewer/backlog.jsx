import React from 'react'
import { Alert, AlertTitle, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription } from '@/components/ui/dialog'
import { Separator } from '@/components/ui/separator'
import { TriangleAlert, Info, Layers3, Milestone, ArrowUpRight } from 'lucide-react'
import { findings, errors } from './findings'
import { nodes, data, get, key, repository } from './layout'

export function BacklogAbout({ open, setOpen }) {
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent className="about max-w-xl!">
        <DialogHeader>
          <DialogTitle>Why scheduling is unavailable</DialogTitle>
          <DialogDescription>{repository} · {nodes.length} open issues</DialogDescription>
        </DialogHeader>
        <section>
          <h3>Taskalisk could not compile this repository</h3>
          {data.errors.map((code) => <p key={code}>{errors[code]} · <code>{code}</code></p>)}
          {!!data.externalCount && (
            <p>{data.externalCount} issues in other repositories also have errors.
              They are excluded from this repository’s count.</p>
          )}
        </section>
        <section>
          <h3>What you can inspect</h3>
          <p>GitHub supplied the open issues and milestones. Taskalisk supplied the findings.
            Each issue appears once. An issue can have several findings.</p>
          <p>Card order follows issue number within each group. Dependencies, critical paths,
            dispatch plans and completion previews require a successful compilation.</p>
        </section>
        <section>
          <h3>Refresh after editing</h3>
          <p>This is a read-only snapshot. Rerun Explorer after correcting the source issues.</p>
          <p className="mono">Run {data.run}</p>
          {data.time && <p className="mono">{data.time}</p>}
        </section>
      </DialogContent>
    </Dialog>
  )
}

export function BacklogDetails({ n, go, filterBy }) {
  return (
    <>
      <div className="meta">
        <span><Layers3 size={15} />{repository}</span>
        {n.milestone && <span><Milestone size={15} />{n.milestone}</span>}
      </div>
      <Separator />
      <h3 className="mt-4">Taskalisk findings · {n.findings.length}</h3>
      {!n.findings.length && (
        <p>No issue-level problem shown for this capture. Scheduling is unavailable until the full plan compiles.</p>
      )}
      {n.findings.map(({ kind, refs }) => {
        const [title, description] = findings[kind]
        const identifier = kind === 'identity' || kind === 'missingId'
        return (
          <Alert key={kind} className="issue-notice" role="note" aria-label={title}>
            {kind === 'container' ? <Info /> : <TriangleAlert />}
            <AlertTitle>{title}</AlertTitle>
            <AlertDescription>
              {description}
              {identifier && (
                <span className="mt-2 block">Expected value
                  <code className="block mt-1 select-all">.id: {n.id}</code>
                </span>
              )}
              {refs.map((ref) => get(ref) ? (
                <Button key={ref} variant="link" className="ref-link" onClick={() => go(ref)}>
                  {key(get(ref))} · {get(ref).title}
                </Button>
              ) : (
                <span key={ref} className="mono mt-1 block">{ref}</span>
              ))}
              <Button variant="link" className="ref-link" onClick={() => filterBy(kind)}>
                Show all with this finding <ArrowUpRight />
              </Button>
            </AlertDescription>
          </Alert>
        )
      })}
      <p className="record-source">Changes on GitHub appear after the next capture.</p>
    </>
  )
}
