<script lang="ts">
	import { Popover as PopoverPrimitive } from "bits-ui";
	import { cn, type WithoutChildrenOrChild } from "#lib/utils.js";
	import PopoverPortal from "./popover-portal.svelte";
	import type { ComponentProps } from "svelte";

	let {
		ref = $bindable(null),
		class: className,
		sideOffset = 4,
		align = "center",
		portalProps,
		...restProps
	}: PopoverPrimitive.ContentProps & {
		portalProps?: WithoutChildrenOrChild<ComponentProps<typeof PopoverPortal>>;
	} = $props();
</script>

<PopoverPortal {...portalProps}>
	<PopoverPrimitive.Content
		bind:ref
		data-slot="popover-content"
		{sideOffset}
		{align}
		class={cn(
			"flex flex-col gap-4 rounded-xl border border-border bg-popover p-4 text-sm text-popover-foreground neu-float duration-100 data-[side=bottom]:slide-in-from-top-2 data-[side=left]:slide-in-from-right-2 data-[side=right]:slide-in-from-left-2 data-[side=top]:slide-in-from-bottom-2 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95 data-[side=inline-end]:slide-in-from-left-2 data-[side=inline-start]:slide-in-from-right-2 z-50 w-72 origin-(--transform-origin) outline-hidden",
			className
		)}
		{...restProps}
	/>
</PopoverPortal>

<style>
	:global([data-slot='popover-content']) {
		max-width: calc(100vw - var(--safe-left) - var(--safe-right) - 16px);
		max-height: var(--bits-popover-content-available-height, calc(100dvh - 16px));
		overflow-y: auto;
		overscroll-behavior: contain;
	}

	:global([data-slot='popover-content'][data-open]) {
		animation-duration: 200ms;
		animation-timing-function: var(--ease-enter);
	}

	:global([data-slot='popover-content'][data-closed]) {
		animation-duration: var(--duration-exit);
		animation-timing-function: var(--ease-exit);
	}

	@media (prefers-reduced-motion: reduce) {
		:global([data-slot='popover-content']) {
			animation: none !important;
		}
	}
</style>
