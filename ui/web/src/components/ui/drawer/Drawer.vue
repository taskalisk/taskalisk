<script lang="ts" setup>
import { computed } from "vue"
import type { DrawerRootEmits, DrawerRootProps } from 'reka-ui'
import { DrawerRoot, useForwardPropsEmits } from 'reka-ui'

const props = withDefaults(defineProps<DrawerRootProps>(), { modal: true, swipeDirection: 'down' })

const emits = defineEmits<DrawerRootEmits>()

const forwarded = useForwardPropsEmits(props, emits)
// Forward absent optional props as omitted keys under exactOptionalPropertyTypes.
const defined = computed(() => Object.fromEntries(
  Object.entries(forwarded.value).filter(([, value]) => value !== undefined),
) as DrawerRootProps)
</script>

<template>
  <DrawerRoot
    v-slot="slotProps"
    v-bind="defined"
  >
    <slot v-bind="slotProps" />
  </DrawerRoot>
</template>
