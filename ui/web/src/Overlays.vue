<script setup lang="ts">
import { computed, watch } from "vue";
import { Button as Press } from "@ui-sdk/vue/button";
import { Button } from "@/components/ui/button";
import { CardContent } from "@/components/ui/card";
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from "@/components/ui/dialog";
import {
  Drawer, DrawerContent, DrawerDescription, DrawerFooter, DrawerHeader, DrawerTitle,
} from "@/components/ui/drawer";
import { Input } from "@/components/ui/input";
import { Kbd } from "@/components/ui/kbd";
import type { Host } from "./host";
import Findings from "./Findings.vue";
import Keys from "./Keys.vue";

const { host, dark } = defineProps<{ host: Host; dark: boolean }>();
const screen = host.screen;
let composition: { field: HTMLInputElement; retired: boolean } | undefined;
const query = computed(() => screen.value.fields.get("query"));
const titles = { palette: "Palette", help: "Help" };
const descriptions = {
  palette: "Enter a query or choose a captured issue.",
  help: "Shortcuts for the layer underneath Help.",
};
const drawerHints = computed(() => screen.value.overlay.length > 1 ? screen.value.hints
  : screen.value.hints.filter(hint => hint.facts.key !== "up" && hint.facts.key !== "down"));

function startComposition(event: CompositionEvent) {
  const field = event.currentTarget;
  if (field instanceof HTMLInputElement) composition = { field, retired: false };
}

watch(screen, (next, before) => {
  if (composition && (next.layer !== "palette" || next.query !== before.query || next.captureKey !== before.captureKey)) {
    // Writing to a live IME buffer can prevent Chrome from sending compositionend.
    composition.retired = true;
  }
}, { flush: "sync" });

function finishComposition(event: Event) {
  if (!composition || event.currentTarget !== composition.field) return;
  // Vue forwards the committed value as input after this capture handler.
  if (composition.retired) composition.field.value = screen.value.query;
  composition = undefined;
}

function removeField() {
  // Removing the input can end the session without a native compositionend.
  composition = undefined;
}

function dismiss() {
  if (!composition?.field.isConnected) host.dispatch(screen.value.shortcuts.get("escape")?.request);
}

function escape(event: KeyboardEvent) {
  if (event.defaultPrevented) return;
  event.preventDefault();
  if (!event.isComposing && event.keyCode !== 229) dismiss();
}

function input(event: Event) {
  const field = event.currentTarget;
  if (!(field instanceof HTMLInputElement) || composition?.field === field ||
    (event instanceof InputEvent && event.isComposing)) return;
  // The frame can advance before Vue patches the field. Read its displayed binding synchronously.
  host.edit(field.dataset.sceneHash ?? "", field.value);
  if (field.value !== screen.value.query) field.value = screen.value.query;
}
</script>

<template>
  <Drawer :open="screen.layer === 'diagnostics'" @update:open="open => !open && dismiss()">
    <!-- Keep the disclosure controls and scroller mounted while Help owns the active layer. -->
    <DrawerContent
      v-if="screen.hasDrawer"
      force-mount
      :class="{ dark, hidden: screen.layer !== 'diagnostics' }"
      :inert="screen.layer !== 'diagnostics'"
      :data-explorer-popup="screen.layer === 'diagnostics' ? host.id : undefined"
      data-bijou-node-id="diagnostics"
      @open-auto-focus.prevent
      @close-auto-focus.prevent
      @escape-key-down="escape"
    >
      <DrawerHeader class="py-2 md:py-4">
        <DrawerTitle class="text-xl font-semibold">Diagnostics</DrawerTitle>
        <DrawerDescription v-if="screen.overlay.some(row => row.request)" class="landscape:max-md:sr-only">
          Select an issue to reveal it in the plan.
        </DrawerDescription>
        <DrawerDescription v-else class="landscape:max-md:sr-only">{{ screen.repository }}</DrawerDescription>
      </DrawerHeader>
      <CardContent class="min-h-0 overflow-auto px-4 py-1">
        <Findings :key="screen.captureKey" :host />
      </CardContent>
      <DrawerFooter v-if="screen.layer === 'diagnostics'" class="flex-row flex-wrap justify-end py-2 md:py-4">
        <Keys :host :hints="drawerHints" />
      </DrawerFooter>
    </DrawerContent>
  </Drawer>
  <Dialog :open="screen.layer === 'help' || screen.layer === 'palette'" @update:open="open => !open && dismiss()">
    <DialogContent
      v-if="screen.layer && screen.layer !== 'diagnostics'"
      class="flex max-h-5/6 flex-col gap-4 sm:max-w-xl"
      :class="{ dark }"
      :data-explorer-popup="host.id"
      :data-bijou-node-id="screen.layer"
      :show-close-button="false"
      @open-auto-focus.prevent
      @close-auto-focus.prevent
      @escape-key-down="escape"
    >
      <DialogHeader>
        <DialogTitle class="text-xl font-semibold">{{ titles[screen.layer] }}</DialogTitle>
        <DialogDescription>{{ descriptions[screen.layer] }}</DialogDescription>
        <Input
          v-if="query"
          v-bind="query.attrs"
          aria-label="Find an issue"
          placeholder="Find an issue…"
          autocomplete="off"
          :model-value="screen.query"
          :data-scene-hash="screen.sceneHash"
          @vue:before-unmount="removeField"
          @compositionstart="startComposition"
          @compositionend.capture="finishComposition"
          @change.capture="finishComposition"
          @input.capture="input"
        />
      </DialogHeader>
      <CardContent class="grid min-h-0 gap-2 overflow-auto p-1">
        <template v-for="row in screen.overlay" :key="row.id">
          <Button
            v-if="row.request" as-child variant="outline"
            class="h-auto justify-start py-3 text-left whitespace-normal wrap-anywhere"
          >
            <Press
              v-bind="host.control(row)"
              :aria-current="row.facts.current === true ? 'true' : undefined"
            >{{ row.label.replace(/^> /, "") }}</Press>
          </Button>
          <CardContent
            v-else-if="row.id !== 'query'"
            v-bind="row.attrs"
            class="rounded-md px-3 py-2 text-base aria-current:bg-accent aria-current:text-accent-foreground"
            :aria-current="row.facts.current === true ? 'true' : undefined"
            tabindex="-1"
          >
            <template v-if="row.facts.key === 'tab'">
              <Kbd>Tab</Kbd> Move focus between controls. Use the {{ row.facts.description }} button to change panes.
            </template>
            <template v-else>
              <Kbd v-if="row.facts.key">{{ row.facts.key }}</Kbd>
              {{ row.facts.key ? row.label.split(" · ").slice(1).join(" · ") : row.label.replace(/^> /, "") }}
            </template>
          </CardContent>
        </template>
      </CardContent>
      <DialogFooter class="flex-row flex-wrap justify-end">
        <Keys :host :hints="screen.hints" />
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>
