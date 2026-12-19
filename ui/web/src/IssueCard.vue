<script setup lang="ts">
import { computed } from "vue";
import { Button as Press } from "@ui-sdk/vue/button";
import { Check, CircleCheck, CircleDot, LockKeyhole } from "@lucide/vue";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import type { Host } from "./host";
import { isolated, issueWarnings, graphNodes } from "./graph-layout";
import { reference, type Field } from "./scene";

const props = defineProps<{ host: Host; row: Field }>();
const screen = props.host.screen;
const repository = computed(() => screen.value.repository);
const node = computed(() => graphNodes(props.host.frame).get(String(props.row.facts.issueId)));
const title = computed(() => props.row.label.split(" · ").slice(props.row.facts.state ? 2 : 1).join(" · "));
const symbols = new Map([["open", CircleDot], ["blocked", LockKeyhole], ["done", CircleCheck]]);
const statusColor = (state: unknown) => state === "blocked" ? "text-destructive" : "text-primary";
const warnings = computed(() => {
  screen.value;
  return issueWarnings(props.host.frame, String(props.row.facts.issueId));
});
const unknown = computed(() => {
  screen.value;
  return Boolean(node.value && "sizeHours" in node.value && node.value.sizeHours === null && node.value.state !== "done");
});
const workstream = computed(() => {
  screen.value;
  return node.value && "workstream" in node.value ? node.value.workstream : null;
});
</script>

<template>
  <Button
    as-child variant="outline"
    class="grid h-auto w-full min-w-0 grid-cols-2 gap-2 bg-card p-3 text-left whitespace-normal
      aria-pressed:border-primary aria-pressed:ring-2 aria-pressed:ring-primary
      focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
  >
    <Press
      v-bind="host.control(row)"
      :disabled="!row.request"
      :aria-label="row.label.replace(/^> /, '')"
      :aria-pressed="row.facts.selected === true"
      :data-status="row.facts.state"
    >
      <Badge
        :variant="row.facts.selected ? 'default' : 'secondary'"
        class="h-auto max-w-full font-mono whitespace-normal wrap-anywhere"
      >
        <Check v-if="row.facts.selected" aria-hidden="true" />{{ reference(repository, row) }}
      </Badge>
      <Badge
        v-if="row.facts.state" variant="ghost" class="justify-self-end px-0 capitalize dark:text-foreground"
        :class="statusColor(row.facts.state)"
      >
        <component :is="symbols.get(String(row.facts.state)) ?? CircleDot" :class="statusColor(row.facts.state)" />
        {{ row.facts.state }}
      </Badge>
      <Badge variant="ghost" class="col-span-2 h-auto w-full justify-start rounded-none p-0 text-sm font-semibold whitespace-normal">
        {{ title }}
      </Badge>
      <Badge v-if="workstream" variant="outline" class="col-span-2 justify-self-start">{{ workstream }}</Badge>
      <Badge v-if="unknown" variant="outline" class="col-span-2 justify-self-start">unknown estimate</Badge>
      <Badge v-if="isolated(host.frame, String(row.facts.issueId))" variant="outline" class="col-span-2 justify-self-start">isolated</Badge>
      <Badge v-for="warning in warnings" :key="warning" variant="secondary" class="col-span-2 h-auto justify-self-start whitespace-normal">
        {{ warning }}
      </Badge>
    </Press>
  </Button>
</template>
