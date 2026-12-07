<script lang="ts">
	import { Select as SelectPrimitive } from "bits-ui";
	import { cn, type WithoutChild } from "#lib/utils.js";
	import type { WithoutChildrenOrChild } from "#lib/utils.js";
	import SelectPortal from "./select-portal.svelte";
	import SelectScrollDownButton from "./select-scroll-down-button.svelte";
	import SelectScrollUpButton from "./select-scroll-up-button.svelte";
	import type { ComponentProps } from "svelte";

	let {
		ref = $bindable(null),
		class: className,
		sideOffset = 4,
		portalProps,
		children,
		preventScroll = true,
		...restProps
	}: WithoutChild<SelectPrimitive.ContentProps> & {
		portalProps?: WithoutChildrenOrChild<ComponentProps<typeof SelectPortal>>;
	} = $props();
</script>

<SelectPortal {...portalProps}>
	<SelectPrimitive.Content
		bind:ref
		{sideOffset}
		{preventScroll}
		data-slot="select-content"
		class={cn(
			"min-w-36 rounded-xl border border-border bg-popover text-popover-foreground neu-float duration-100 data-[side=bottom]:slide-in-from-top-2 data-[side=left]:slide-in-from-right-2 data-[side=right]:slide-in-from-left-2 data-[side=top]:slide-in-from-bottom-2 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95 data-[side=inline-end]:slide-in-from-left-2 data-[side=inline-start]:slide-in-from-right-2 relative isolate z-50 overflow-x-hidden overflow-y-auto",
			className
		)}
		{...restProps}
	>
		<SelectScrollUpButton />
		<SelectPrimitive.Viewport
			class={cn(
				"h-(--bits-select-anchor-height) w-full min-w-(--bits-select-anchor-width) scroll-my-1"
			)}
		>
			{@render children?.()}
		</SelectPrimitive.Viewport>
		<SelectScrollDownButton />
	</SelectPrimitive.Content>
</SelectPortal>

<style>
	:global([data-slot='select-content']) {
		max-width: calc(100vw - var(--safe-left) - var(--safe-right) - 16px);
		max-height: var(--bits-select-content-available-height, calc(100dvh - 16px));
		overscroll-behavior: contain;
	}

	:global([data-slot='select-content'][data-open]) {
		animation-duration: 200ms;
		animation-timing-function: var(--ease-enter);
	}

	:global([data-slot='select-content'][data-closed]) {
		animation-duration: var(--duration-exit);
		animation-timing-function: var(--ease-exit);
	}

	@media (max-width: 767px) {
		:global([data-slot='select-content'] [data-slot='select-item']) {
			min-height: 44px;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		:global([data-slot='select-content']) {
			animation: none !important;
		}
	}
</style>
