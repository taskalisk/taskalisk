<script setup lang="ts">
import { computed } from "vue";
import { Button as Press } from "@ui-sdk/vue/button";
import { Check, Info } from "@lucide/vue";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { CardDescription } from "@/components/ui/card";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import CompilerDetails from "./CompilerDetails.vue";
import type { Host } from "./host";
import { reference, type Field } from "./scene";

const { host } = defineProps<{ host: Host }>();
const screen = host.screen;
const rows = computed(() => screen.value.group("diagnostics"));
const note = computed(() => {
  const [first] = rows.value;
  return rows.value.length === 1 && first?.facts.code === "container.excluded" &&
    first.facts.issueId && !first.request ? first : null;
});

const labels = new Map([
  ["taskalisk.acceptance-missing", "Missing acceptance heading"],
  ["taskalisk.outcome-missing", "Missing outcome heading"],
  ["taskalisk.scope-missing", "Missing scope heading"],
  ["container.excluded", "Container represented by its children"],
  ["issue.untrusted", "Issue from an untrusted source"],
  ["issue.opaque", "Issue content unavailable"],
  ["frontmatter.violation", "Invalid issue frontmatter"],
]);
function label(row: Field) {
  const code = String(row.facts.code);
  return labels.get(code) ?? code.replace(/[.-]/g, " ");
}
</script>

<template>
  <Alert
    v-if="note" v-bind="note.attrs" role="note" tabindex="-1"
    :aria-current="note.facts.current === true ? 'true' : undefined"
  >
    <Info />
    <AlertTitle role="heading" aria-level="3">Capture note</AlertTitle>
    <AlertDescription class="text-base text-foreground">
      {{ reference(screen.repository, note) }} groups the tasks in this plan. Only its children appear in the graph.
      <CompilerDetails :row="note" />
    </AlertDescription>
  </Alert>
  <CardDescription v-else-if="rows[0]?.id === 'no-findings'" v-bind="rows[0].attrs">
    {{ rows[0].label }}
  </CardDescription>
  <Table v-else class="table-fixed">
    <TableHeader>
      <TableRow>
        <TableHead scope="col" class="w-1/3 sm:w-1/4">Issue</TableHead>
        <TableHead scope="col">Finding</TableHead>
      </TableRow>
    </TableHeader>
    <TableBody>
      <TableRow v-for="row in rows" :key="row.id" :data-state="row.facts.current ? 'selected' : undefined">
        <TableCell class="whitespace-normal wrap-anywhere">
          <Button v-if="row.request" as-child variant="link" class="h-auto max-w-full p-1 text-base whitespace-normal">
            <Press
              v-bind="host.control(row)"
              :aria-current="row.facts.current === true ? 'true' : undefined"
              :aria-label="'Reveal ' + row.facts.issueId + ' · ' + label(row)"
            >
              <Check v-if="row.facts.current" aria-hidden="true" />{{ row.facts.issueId }}
            </Press>
          </Button>
          <CardDescription
            v-else v-bind="row.attrs" tabindex="-1"
            :aria-current="row.facts.current === true ? 'true' : undefined"
          >
            {{ row.facts.issueId ?? "Plan" }}
            <template v-if="!screen.hasDrawer">{{ row.facts.code }}</template>
          </CardDescription>
        </TableCell>
        <TableCell class="text-base font-medium whitespace-normal wrap-anywhere">
          {{ label(row) }}
          <CompilerDetails :row />
        </TableCell>
      </TableRow>
    </TableBody>
  </Table>
</template>
