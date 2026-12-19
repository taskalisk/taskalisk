<script setup lang="ts">
import { Button as Press } from "@ui-sdk/vue/button";
import { CircleHelp, ListChecks, PanelsTopLeft, Search } from "@lucide/vue";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import type { Host } from "./host";
import type { Field } from "./scene";

defineProps<{ host: Host; hints: readonly Field[] }>();
const icons = new Map([["/", Search], ["?", CircleHelp], ["d", ListChecks], ["v", PanelsTopLeft]]);
</script>

<template>
  <Button v-for="hint in hints" :key="hint.id" as-child variant="outline" class="px-2 sm:px-2.5">
    <Press v-bind="host.control(hint)" :aria-label="String(hint.facts.description)">
      <template v-if="icons.has(String(hint.facts.key))">
        <component :is="icons.get(String(hint.facts.key))" data-icon="inline-start" />
        <Badge
          variant="ghost" class="p-0 text-sm"
          :class="{ 'hidden sm:inline-flex': hint.facts.key !== 'd' }"
        >{{ hint.facts.description }}</Badge>
      </template>
      <template v-else>{{ hint.facts.description }}</template>
      <Kbd v-if="hint.facts.key !== 'tab'">{{ hint.facts.key }}</Kbd>
    </Press>
  </Button>
</template>
