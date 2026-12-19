<script lang="ts" setup>
import type { DrawerCloseProps } from 'reka-ui'
import { DrawerClose } from 'reka-ui'

const props = withDefaults(defineProps<DrawerCloseProps>(), { as: 'button' })
</script>

<template>
  <DrawerClose
    data-slot="drawer-close"
    v-bind="props"
  >
    <slot />
  </DrawerClose>
</template>
