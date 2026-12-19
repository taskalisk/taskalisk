<script lang="ts" setup>
import type { DrawerTriggerProps } from 'reka-ui'
import { DrawerTrigger } from 'reka-ui'

const props = withDefaults(defineProps<DrawerTriggerProps>(), { as: 'button' })
</script>

<template>
  <DrawerTrigger
    data-slot="drawer-trigger"
    v-bind="props"
  >
    <slot />
  </DrawerTrigger>
</template>
