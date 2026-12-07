<script lang="ts">
	import { Dialog as SheetPrimitive } from "bits-ui";
	import XIcon from "@lucide/svelte/icons/x";
	import { Button } from "#lib/components/ui/button/index.js";
	import { cn, type WithoutChildrenOrChild } from "#lib/utils.js";
	import * as Sheet from "./index.js";
	import SheetPortal from "./sheet-portal.svelte";
	import type { Snippet } from "svelte";
	import type { ComponentProps } from "svelte";
	import { m } from "#lib/paraglide/messages.js";

	let {
		ref = $bindable(null),
		class: className,
		portalProps,
		children,
		side = "right",
		showCloseButton = true,
		...restProps
	}: WithoutChildrenOrChild<SheetPrimitive.ContentProps> & {
		portalProps?: WithoutChildrenOrChild<ComponentProps<typeof SheetPortal>>;
		children: Snippet;
		/** Edge of the viewport the panel slides from. */
		side?: "left" | "right" | "bottom";
		showCloseButton?: boolean;
	} = $props();

	const base =
		"fixed z-50 flex flex-col gap-4 border-border bg-popover p-6 text-sm text-popover-foreground shadow-lg outline-none";

	const sides = {
		left:
			"inset-y-0 left-0 h-full w-[min(88vw,22rem)] border-r data-open:animate-in data-open:slide-in-from-left data-open:duration-200 data-closed:animate-out data-closed:slide-out-to-left data-closed:duration-200",
		right:
			"inset-y-0 right-0 h-full w-3/4 border-l sm:max-w-sm data-open:animate-in data-open:slide-in-from-right data-open:duration-200 data-closed:animate-out data-closed:slide-out-to-right data-closed:duration-200",
		bottom:
			"inset-x-0 bottom-0 max-h-[90dvh] rounded-t-2xl border-t pb-[calc(1.5rem+env(safe-area-inset-bottom))] data-open:animate-in data-open:slide-in-from-bottom data-open:duration-200 data-closed:animate-out data-closed:slide-out-to-bottom data-closed:duration-200"
	};
</script>

<SheetPortal {...portalProps}>
	<Sheet.Overlay />
	<SheetPrimitive.Content
		bind:ref
		data-slot="sheet-content"
		data-side={side}
		class={cn(base, sides[side], className)}
		{...restProps}
	>
		{@render children?.()}
		{#if showCloseButton}
			<SheetPrimitive.Close data-slot="sheet-close">
				{#snippet child({ props })}
					<Button variant="ghost" class="absolute top-4 right-4" size="icon-sm" {...props}>
						<XIcon />
						<span class="sr-only">{m['mobile.close']()}</span>
					</Button>
				{/snippet}
			</SheetPrimitive.Close>
		{/if}
	</SheetPrimitive.Content>
</SheetPortal>

<style>
	:global([data-slot='sheet-content']) {
		max-height: 100dvh;
		overscroll-behavior: contain;
	}

	:global([data-slot='sheet-content'][data-open]) {
		animation: sheet-enter var(--duration-enter) var(--ease-enter) both;
	}

	:global([data-slot='sheet-content'][data-closed]) {
		animation: sheet-exit var(--duration-exit) var(--ease-exit) both;
	}

	@keyframes sheet-enter {
		from {
			opacity: 0;
			translate: var(--sheet-enter-x, 0) var(--sheet-enter-y, 0);
		}
		to {
			opacity: 1;
			translate: 0 0;
		}
	}

	@keyframes sheet-exit {
		to {
			opacity: 0;
			translate: var(--sheet-exit-x, 0) var(--sheet-exit-y, 0);
		}
	}

	:global([data-slot='sheet-content'][data-side='left']) {
		--sheet-enter-x: -24px;
		--sheet-exit-x: -16px;
	}

	:global([data-slot='sheet-content'][data-side='right']) {
		--sheet-enter-x: 24px;
		--sheet-exit-x: 16px;
	}

	:global([data-slot='sheet-content'][data-side='bottom']) {
		--sheet-enter-y: 24px;
		--sheet-exit-y: 16px;
	}

	:global([data-slot='sheet-content'][data-side='left']) {
		padding-top: calc(3.5rem + var(--safe-top));
		padding-right: max(0.75rem, var(--safe-right));
		padding-bottom: var(--safe-bottom);
		padding-left: max(0.75rem, var(--safe-left));
	}

	:global([data-slot='sheet-content'][data-side='right']) {
		padding-top: calc(1.5rem + var(--safe-top));
		padding-right: max(1.5rem, var(--safe-right));
		padding-left: max(1.5rem, var(--safe-left));
	}

	:global([data-slot='sheet-content'][data-side='bottom']) {
		max-height: calc(100dvh - var(--safe-top));
		padding-right: max(1.5rem, var(--safe-right));
		padding-left: max(1.5rem, var(--safe-left));
	}

	:global([data-slot='sheet-content'][data-side='left'] [data-slot='sheet-close']) {
		top: calc(0.5rem + var(--safe-top));
	}

	@media (prefers-reduced-motion: reduce) {
		:global([data-slot='sheet-content']) {
			animation: none !important;
		}
	}
</style>
