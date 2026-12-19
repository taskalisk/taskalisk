<script lang="ts" setup>
import type { DrawerTitleProps } from 'reka-ui'
import type { HTMLAttributes } from 'vue'
import { reactiveOmit } from '@vueuse/core'
import { cn } from 'cn'
import { DrawerTitle } from 'reka-ui'

const props = withDefaults(defineProps<DrawerTitleProps & { class?: HTMLAttributes['class'] }>(), { as: 'h2' })

const delegatedProps = reactiveOmit(props, 'class')
</script>

<template>
  <DrawerTitle
    data-slot="drawer-title"
    v-bind="delegatedProps"
    :class="cn('text-foreground font-medium cn-font-heading', props.class)"
  >
    <slot />
  </DrawerTitle>
</template>
