<script setup lang="ts">
import { computed } from "vue";
import { ChevronDown, ChevronRight } from "@lucide/vue";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import type { Field } from "./scene";

const { row } = defineProps<{ row: Field }>();
// Finding indices can be reused. A cursor move alone leaves the evidence intact.
const evidence = computed(() => row.label.replace(/^> /, ""));
</script>

<template>
  <Collapsible :key="evidence" v-slot="{ open }">
    <CollapsibleTrigger as-child>
      <Button variant="ghost" size="sm" class="px-1 text-muted-foreground">
        <ChevronDown v-if="open" /><ChevronRight v-else />Compiler details
      </Button>
    </CollapsibleTrigger>
    <CollapsibleContent class="rounded-md bg-muted p-3 font-mono text-sm whitespace-normal wrap-anywhere">
      {{ evidence }}
    </CollapsibleContent>
  </Collapsible>
</template>
