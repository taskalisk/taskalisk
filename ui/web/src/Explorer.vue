<script setup lang="ts">
import { computed, ref } from "vue";
import { useEventListener, usePreferredDark } from "@vueuse/core";
import { Button as Press } from "@ui-sdk/vue/button";
import {
  Check, CircleCheck, CircleDot, Layers, LockKeyhole, Monitor, Moon, Network, PanelRight, Sun, Waypoints,
} from "@lucide/vue";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ButtonGroup } from "@/components/ui/button-group";
import {
  Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle,
} from "@/components/ui/card";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Kbd } from "@/components/ui/kbd";
import { Separator } from "@/components/ui/separator";
import type { Host } from "./host";
import { reference, type Field } from "./scene";
import { navigate } from "./keyboard";
import Findings from "./Findings.vue";
import Overlays from "./Overlays.vue";
import Keys from "./Keys.vue";

const { host } = defineProps<{ host: Host }>();
const screen = host.screen;
const themes = { System: Monitor, Light: Sun, Dark: Moon };
const mode = ref<keyof typeof themes>("System");
const preferred = usePreferredDark();
const dark = computed(() => mode.value === "Dark" || (mode.value === "System" && preferred.value));
const menu = ref(false);
const scope = computed(() => screen.value.fields.get("scope"));
const inspector = computed(() => screen.value.fields.get("selection"));
const selected = computed(() => screen.value.fields.get("issue:" + inspector.value?.facts.issueId));
const repository = computed(() => screen.value.repository);
const name = computed(() => {
  const [owner, repo] = repository.value.split("/");
  return repo ? owner + " / " + repo.charAt(0).toUpperCase() + repo.slice(1) : repository.value;
});
const columns = computed(() => screen.value.lanes.length > 1 && host.frame.view === "graph");
const footer = computed(() => screen.value.fields.get("focus"));
const palette = computed(() => screen.value.hints.filter(hint => hint.facts.key === "/"));
const toolbar = computed(() => screen.value.hints.filter(hint => ["v", "d", "?"].includes(String(hint.facts.key))));
const rest = computed(() => screen.value.hints.filter(hint => !toolbar.value.includes(hint) && !palette.value.includes(hint)));
const title = (row: Field) => row.label.split(" · ").slice(row.facts.state ? 2 : 1).join(" · ");
const symbols = new Map([["open", CircleDot], ["blocked", LockKeyhole], ["done", CircleCheck]]);
const statusColor = (state: unknown) => state === "blocked" ? "text-destructive" : "text-primary";

useEventListener(host.target.ownerDocument, "keydown", event => {
  if (!menu.value) navigate(host, event);
});
</script>

<template>
  <Card
    class="h-dvh gap-0 rounded-none py-0 text-base wrap-anywhere ring-0"
    :class="{ dark }" data-bijou-node-id="explorer.root"
  >
    <CardHeader class="flex shrink-0 items-center gap-2 px-3 py-3 sm:gap-3 sm:px-6">
      <Badge class="hidden size-10 rounded-lg sm:inline-flex"><Waypoints class="size-5" aria-hidden="true" /></Badge>
      <CardContent class="mr-auto min-w-0 px-0">
        <CardTitle role="heading" aria-level="1" class="truncate text-lg font-semibold tracking-tight sm:text-xl">
          {{ name }}
        </CardTitle>
        <CardDescription v-if="scope" v-bind="scope.attrs" :title="scope.label" class="line-clamp-2 text-xs sm:text-sm">
          {{ scope.label.replaceAll(" " + repository + "#", " #") }}
        </CardDescription>
      </CardContent>
      <Keys v-if="!screen.layer" :host :hints="palette" />
      <Badge variant="secondary" class="hidden font-mono md:inline-flex">{{ screen.artifactHash.slice(0, 10) }}</Badge>
      <DropdownMenu v-model:open="menu">
        <DropdownMenuTrigger as-child>
          <Button variant="outline" size="icon-lg" :aria-label="'Theme · ' + mode">
            <component :is="themes[mode]" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" :class="{ dark }">
          <DropdownMenuGroup>
            <DropdownMenuItem
              v-for="(icon, name) in themes" :key="name" :text-value="name"
              @select="mode = name"
            >
              <component :is="icon" />{{ name }}<Check v-if="mode === name" aria-label="Selected" />
            </DropdownMenuItem>
          </DropdownMenuGroup>
        </DropdownMenuContent>
      </DropdownMenu>
    </CardHeader>

    <Separator />
    <CardHeader class="flex shrink-0 flex-wrap items-center gap-2 px-3 py-2 sm:px-6" data-explorer-toolbar>
      <Badge class="mr-auto hidden h-8 gap-2 rounded-md px-3 text-sm sm:inline-flex"><Network />Explore</Badge>
      <slot name="mode" />
      <ButtonGroup v-if="!screen.layer" aria-label="Explorer tools" class="mx-auto sm:mr-0">
        <Keys :host :hints="toolbar" />
      </ButtonGroup>
    </CardHeader>
    <Separator />
    <CardContent class="flex min-h-0 flex-1 flex-col bg-muted px-0 landscape:flex-row sm:flex-row">
      <CardContent
        class="flex min-h-0 min-w-0 flex-1 flex-col gap-4 overflow-auto p-4"
        :class="{ 'sm:flex-row sm:flex-wrap sm:content-start sm:items-start': columns }"
        tabindex="-1" data-explorer-board :data-view="host.frame.view" role="region" aria-label="Issues"
      >
        <CardTitle v-if="screen.fields.has('empty')" data-bijou-node-id="empty">
          {{ screen.fields.get("empty")?.label }}
        </CardTitle>
        <CardContent
          v-for="group in screen.lanes" :key="group.id" :data-bijou-node-id="group.id"
          class="min-w-0 shrink-0 space-y-3 px-0"
          :class="columns && (group.id === 'completed' ? 'sm:basis-full' : 'sm:grow sm:basis-44')"
        >
          <CardHeader class="px-0">
            <CardTitle v-bind="group.heading.attrs" role="heading" aria-level="2" class="flex items-center gap-2">
              {{ group.heading.label }} <Badge variant="secondary">{{ group.rows.length }}</Badge>
            </CardTitle>
          </CardHeader>
          <CardContent
            class="grid gap-3 px-0"
            :class="{ 'sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4': !columns || group.id === 'completed' }"
          >
            <Button
              v-for="row in group.rows" :key="row.id" as-child variant="outline"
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
                  {{ title(row) }}
                </Badge>
              </Press>
            </Button>
          </CardContent>
        </CardContent>
        <Card v-if="!screen.hasDrawer && screen.group('diagnostics').length" data-bijou-node-id="diagnostics" class="shrink-0">
          <CardHeader><CardTitle role="heading" aria-level="2">Diagnostics</CardTitle></CardHeader>
          <CardContent><Findings :key="screen.captureKey" :host /></CardContent>
        </Card>
      </CardContent>

      <Card
        class="h-2/5 shrink-0 gap-3 rounded-none py-3 landscape:h-full max-sm:landscape:w-2/5 sm:h-full sm:w-64 lg:w-80 xl:w-88"
        role="complementary" aria-label="Inspector" data-bijou-node-id="inspector"
      >
        <CardHeader class="flex items-center gap-2 max-md:landscape:sr-only">
          <PanelRight aria-hidden="true" />
          <CardTitle role="heading" aria-level="2" class="font-semibold">Task details</CardTitle>
        </CardHeader>
        <Separator class="max-md:landscape:hidden" />
        <CardContent aria-live="polite" class="min-h-0 space-y-4 overflow-auto">
          <CardContent
            v-if="inspector" v-bind="inspector.attrs" class="space-y-2 px-0"
            role="group" :aria-label="inspector.label" :data-status="selected?.facts.state"
          >
            <template v-if="selected">
              <CardHeader class="flex items-center gap-2 px-0">
                <Badge variant="secondary" class="h-auto min-w-0 font-mono whitespace-normal wrap-anywhere">
                  {{ reference(repository, selected) }}
                </Badge>
                <Badge
                  v-if="selected.facts.state" variant="ghost" class="capitalize dark:text-foreground"
                  :class="statusColor(selected.facts.state)"
                >
                  <component :is="symbols.get(String(selected.facts.state)) ?? CircleDot" :class="statusColor(selected.facts.state)" />
                  {{ selected.facts.state }}
                </Badge>
              </CardHeader>
              <CardTitle class="text-xl leading-tight font-semibold tracking-tight max-md:landscape:text-base">
                {{ title(selected) }}
              </CardTitle>
              <CardDescription class="flex items-center gap-2"><Layers class="size-4" /> {{ selected.facts.issueId }}</CardDescription>
            </template>
            <CardTitle v-else>{{ inspector.label }}</CardTitle>
          </CardContent>
          <template v-for="detail in screen.group('dependencies')" :key="detail.id">
            <Separator />
            <CardDescription v-bind="detail.attrs" class="text-foreground">{{ detail.label }}</CardDescription>
          </template>
          <template v-for="group in screen.readouts" :key="group.id">
            <Separator />
            <CardTitle :data-bijou-node-id="group.id">{{ group.label }}</CardTitle>
            <CardDescription v-for="row in group.items" :key="row.id" v-bind="row.attrs">
              {{ row.label }}
            </CardDescription>
          </template>
        </CardContent>
      </Card>
    </CardContent>
    <Separator />
    <CardFooter data-bijou-node-id="footer" class="shrink-0 flex-wrap gap-2 px-3 py-2 sm:px-6">
      <CardDescription v-if="footer" v-bind="footer.attrs" class="sr-only sm:not-sr-only sm:mr-auto">
        {{ footer.label }}
      </CardDescription>
      <CardDescription v-if="!screen.layer" class="hidden md:block"><Kbd>h j k l</Kbd> Move</CardDescription>
      <CardDescription v-if="palette.length" class="hidden md:block"><Kbd>Esc</Kbd> Palette</CardDescription>
      <Keys v-if="!screen.layer" :host :hints="rest" />
    </CardFooter>
  </Card>
  <Overlays :host :dark />
</template>
