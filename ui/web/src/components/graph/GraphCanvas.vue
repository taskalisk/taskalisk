<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { CardHeader, CardTitle } from "@/components/ui/card";
import { Badge } from "@/components/ui/badge";
import type { Frame } from "../../../../dist/frame.js";
import {
  CARD, cardCenter, layoutGraph, type GroupBy,
} from "../../graph-layout";
import type { Field } from "../../scene";
import { graphNodes } from "../../graph-layout";

const props = defineProps<{
  rows: readonly Field[];
  frame: Frame;
  groupBy: GroupBy;
  zoom: number;
  selected: string | null;
  spatial: boolean;
}>();

const emit = defineEmits<{ pan: [x: number, y: number] }>();
const pan = ref({ x: 0, y: 0 });
const board = ref<HTMLElement | null>(null);
const nodes = computed(() => graphNodes(props.frame));
const layout = computed(() => layoutGraph(props.rows, nodes.value, props.groupBy));
const placed = computed(() => {
  const cards = new Map(layout.value.bands.flatMap(band => band.cards.map(card => [card.row.id, card])));
  return props.rows.map(row => ({ row, card: cards.get(row.id) }));
});
const arrows = computed(() => {
  if (!props.spatial || props.frame.observation.kind !== "graph") return [];
  const visible = new Set(props.rows.map(row => String(row.facts.issueId)));
  return props.frame.observation.edges.declared.flatMap(edge => {
    if (!visible.has(edge.from) || !visible.has(edge.to)) return [];
    const from = cardCenter(layout.value, edge.from);
    const to = cardCenter(layout.value, edge.to);
    if (!from || !to) return [];
    const startX = from.card.x + CARD.width;
    const startY = from.y;
    const endX = to.card.x;
    const endY = to.y;
    const mid = (startX + endX) / 2;
    return [{
      id: edge.from + ">" + edge.to,
      d: `M ${startX} ${startY} C ${mid} ${startY}, ${mid} ${endY}, ${endX} ${endY}`,
    }];
  });
});

function reveal(issueId: string | null) {
  if (!issueId || !board.value) return;
  const card = board.value.querySelector<HTMLElement>('[data-bijou-node-id="issue:' + issueId + '"]');
  if (!card) return;
  if (!props.spatial) {
    card.scrollIntoView({ block: "nearest", inline: "nearest" });
    return;
  }
  const view = board.value.getBoundingClientRect();
  const rect = card.getBoundingClientRect();
  let x = pan.value.x;
  let y = pan.value.y;
  if (rect.left < view.left + 8) x += view.left + 8 - rect.left;
  if (rect.top < view.top + 8) y += view.top + 8 - rect.top;
  if (rect.right > view.right - 8) x -= rect.right - (view.right - 8);
  if (rect.bottom > view.bottom - 8) y -= rect.bottom - (view.bottom - 8);
  pan.value = { x, y };
  emit("pan", x, y);
}

watch(() => [props.selected, props.zoom, props.groupBy, props.rows, props.spatial] as const, async () => {
  await nextTick();
  await new Promise(requestAnimationFrame);
  reveal(props.selected);
}, { immediate: true });

defineExpose({
  fit() {
    if (!board.value) return 1;
    const view = board.value.getBoundingClientRect();
    const next = Math.min(1, (view.width - 16) / layout.value.width, (view.height - 16) / layout.value.height);
    pan.value = { x: 8, y: 8 };
    return Number.isFinite(next) && next > 0 ? next : 1;
  },
  reveal,
});
</script>

<template>
  <div
    ref="board" data-explorer-canvas class="relative min-h-0 flex-1"
    :class="spatial ? 'overflow-hidden' : 'overflow-visible'"
    :data-zoom="zoom.toFixed(2)"
  >
    <div
      class="origin-top-left"
      :class="spatial ? 'absolute top-0 left-0' : 'relative flex flex-col gap-3'"
      :style="spatial ? {
        width: layout.width + 'px', height: layout.height + 'px',
        transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
      } : undefined"
    >
      <svg
        v-if="spatial" class="pointer-events-none absolute inset-0 overflow-visible text-primary"
        :width="layout.width" :height="layout.height"
      >
        <defs>
          <marker id="explorer-arrow" viewBox="0 0 10 10" refX="10" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse">
            <path d="M 0 0 L 10 5 L 0 10 z" fill="currentColor" />
          </marker>
        </defs>
        <path
          v-for="arrow in arrows" :key="arrow.id" :d="arrow.d" fill="none" stroke="currentColor"
          stroke-width="2" marker-end="url(#explorer-arrow)" :data-explorer-edge="arrow.id"
        />
      </svg>
      <div
        v-for="band in layout.bands" v-show="spatial" :key="band.id" class="absolute"
        :style="{ left: band.x + 'px', top: band.y + 'px', width: band.width + 'px' }"
      >
        <CardHeader class="px-0 py-1">
          <CardTitle role="heading" aria-level="2" class="flex items-center gap-2 text-sm">
            {{ band.label }} <Badge variant="secondary">{{ band.cards.length }}</Badge>
          </CardTitle>
        </CardHeader>
      </div>
      <div
        v-for="item in placed" :key="item.row.id"
        :class="spatial ? 'absolute' : 'relative'"
        :style="spatial && item.card ? {
          left: item.card.x + 'px', top: item.card.y + 'px', width: CARD.width + 'px', height: CARD.height + 'px',
        } : undefined"
      >
        <slot :row="item.row" />
      </div>
    </div>
  </div>
</template>
