"use client"

import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "@ui-sdk/react/popover"
import { ArrowRight, ArrowUpRight, Bot, FileText, X } from "lucide-react"
import { badgeVariants } from "@/components/ui/badge"
import { buttonVariants } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"

export interface AiEvidence {
  readonly id: string
  readonly label: string
  readonly href?: string
}

export interface AiBadgeProps {
  readonly subject: string
  readonly provenance: string
  readonly explanation: string
  readonly evidence: readonly AiEvidence[]
  readonly nextAction?: string
  readonly marker?: "robot" | "icon-only" | "text"
}

function evidenceLink(href: string | undefined): string | undefined {
  if (!href) return
  try {
    const url = new URL(href)
    if (url.protocol !== "https:" && url.protocol !== "http:") return
    if (url.username || url.password) return
    return url.href
  } catch {
    return
  }
}

const triggerStyle = badgeVariants({
  variant: "secondary",
  class:
    "min-h-7 min-w-7 cursor-pointer hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring",
})
const closeStyle = buttonVariants({ variant: "ghost", size: "icon-sm" })

export function AiBadge({
  subject,
  provenance,
  explanation,
  evidence,
  nextAction,
  marker = "robot",
}: AiBadgeProps) {
  // Mount outside the parent card so its :has() layout does not react to this card’s slots.
  const container = globalThis.document?.body ?? null
  return (
    <Popover openOnHover delay={200} closeDelay={200}>
      <PopoverTrigger type="button" className={triggerStyle} aria-label={"AI details for " + subject}>
        {marker === "text" ? (
          "[AI]"
        ) : (
          <>
            <Bot aria-hidden="true" />
            {marker !== "icon-only" && "AI"}
          </>
        )}
      </PopoverTrigger>
      <PopoverContent
        container={container}
        sideOffset={8}
        className="w-88 max-w-[calc(100vw-2rem)] max-h-[min(80dvh,var(--available-height,80dvh))] overflow-y-auto rounded-xl bg-popover p-0 text-start text-popover-foreground shadow-lg ring-1 ring-border [overflow-wrap:anywhere]"
      >
        <Card>
          <CardHeader className="grid-cols-[minmax(0,1fr)_auto]">
            <CardTitle className="flex items-start gap-2">
              <Bot aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
              <PopoverTitle>{subject}</PopoverTitle>
            </CardTitle>
            <CardDescription>Provenance · {provenance.trim() || "Unknown"}</CardDescription>
            <CardAction>
              <PopoverClose type="button" className={closeStyle} aria-label="Close AI details">
                <X aria-hidden="true" />
              </PopoverClose>
            </CardAction>
          </CardHeader>
          <CardContent className="grid gap-4">
            <div className="grid gap-1">
              <h3 className="font-medium">Explanation</h3>
              <PopoverDescription className="whitespace-pre-line">
                {explanation.trim() || "No explanation supplied."}
              </PopoverDescription>
            </div>
            <div className="grid gap-2">
              <h3 className="font-medium">Evidence</h3>
              {evidence.length ? (
                <ul className="grid gap-2">
                  {evidence.map(({ id, label, href }) => {
                    const link = evidenceLink(href)
                    return (
                      <li key={id} className="flex items-start gap-2">
                        <FileText
                          aria-hidden="true"
                          className="mt-0.5 size-4 shrink-0 text-muted-foreground"
                        />
                        {link ? (
                          <a
                            href={link}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-primary underline underline-offset-4"
                          >
                            {label}
                            <ArrowUpRight aria-hidden="true" className="ms-1 inline size-3" />
                            <span className="sr-only"> (opens in a new tab)</span>
                          </a>
                        ) : (
                          <span>{label}</span>
                        )}
                      </li>
                    )
                  })}
                </ul>
              ) : (
                <CardDescription>No evidence supplied.</CardDescription>
              )}
            </div>
          </CardContent>
          <CardFooter className="items-start gap-2">
            <ArrowRight aria-hidden="true" className="mt-0.5 size-4 shrink-0 rtl:rotate-180" />
            <div className="grid gap-1">
              <h3 className="font-medium">Next action</h3>
              <p>{nextAction?.trim() || "No action suggested."}</p>
            </div>
          </CardFooter>
        </Card>
      </PopoverContent>
    </Popover>
  )
}
