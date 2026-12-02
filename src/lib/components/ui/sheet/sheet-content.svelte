<script lang="ts">
	import { Dialog as SheetPrimitive } from "bits-ui";
	import XIcon from "@lucide/svelte/icons/x";
	import { Button } from "#lib/components/ui/button/index.js";
	import { cn, type WithoutChildrenOrChild } from "#lib/utils.js";
	import * as Sheet from "./index.js";
	import SheetPortal from "./sheet-portal.svelte";
	import type { Snippet } from "svelte";
	import type { ComponentProps } from "svelte";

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
		side?: "right" | "bottom";
		showCloseButton?: boolean;
	} = $props();

	const base =
		"fixed z-50 flex flex-col gap-4 border-border bg-popover p-6 text-sm text-popover-foreground shadow-lg outline-none";

	const sides = {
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
						<span class="sr-only">Close</span>
					</Button>
				{/snippet}
			</SheetPrimitive.Close>
		{/if}
	</SheetPrimitive.Content>
</SheetPortal>
