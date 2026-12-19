import type { Observation } from "./observation.js";

type View = "graph" | "issues";
export type Perspective = "explore" | "critical" | "plan";
type Pane = "viewport" | "list";
export type Overlay =
  | { readonly kind: "diagnostics" | "help"; readonly index: number }
  | { readonly kind: "palette"; readonly query: string };
type Target = Overlay["kind"] | Pane;

export interface FocusIntent {
  readonly run: string;
  readonly view: View;
  readonly sequence: number;
  readonly target: Target;
  readonly issueId: string | null;
}

export interface FocusPort {
  focus(request: FocusIntent): Promise<boolean>;
}

export interface Frame {
  readonly observation: Observation;
  readonly perspective?: Perspective;
  readonly view: View;
  readonly panes: Readonly<Record<View, Pane>>;
  readonly selected: string | null;
  readonly hidden: readonly string[];
  readonly overlays: readonly Overlay[];
  readonly sequence: number;
  readonly pending: FocusIntent | null;
}

export type FocusResult = { readonly type: "focus-result"; readonly request: FocusIntent; readonly ok: boolean };
export type Message =
  | { readonly type: "key"; readonly key: string }
  | { readonly type: "row"; readonly from: View | "diagnostics"; readonly issueId: string }
  | { readonly type: "palette"; readonly issueId: string }
  | FocusResult;

export type Command =
  | { readonly type: "perspective"; readonly perspective: Perspective }
  | { readonly type: "open"; readonly layer: Overlay["kind"] }
  | { readonly type: "move"; readonly delta: -1 | 1 }
  | { readonly type: "edit"; readonly query: string }
  | { readonly type: "reveal"; readonly issueId: string }
  | { readonly type: "dismiss" | "tab" | "switch" | "focus" };

export interface Hint {
  readonly key: string;
  readonly source: "frame" | "pane" | "global" | "page" | Overlay["kind"];
  readonly description: string;
}

export interface Description {
  readonly keyPriority: "frame-first";
  readonly layers: readonly string[];
  readonly focus: Target;
  readonly footer: readonly Hint[];
  readonly help: readonly Hint[];
}

export interface Route {
  readonly visited: readonly string[];
  readonly handledBy: string | null;
  readonly stoppedBy: string | null;
}

export interface Step {
  readonly frame: Frame;
  readonly commands: readonly Command[];
  readonly effect: FocusIntent | null;
  readonly route: Route | null;
  readonly diagnostic: "stale-target" | "inactive-source" | "stale-focus" | "focus-failed" | null;
}
