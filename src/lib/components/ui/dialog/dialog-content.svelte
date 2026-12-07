<script lang="ts">
	import { Dialog as DialogPrimitive } from "bits-ui";
	import XIcon from '@lucide/svelte/icons/x';
	import { Button } from "#lib/components/ui/button/index.js";
	import { cn, type WithoutChildrenOrChild } from "#lib/utils.js";
	import * as Dialog from "./index.js";
	import DialogPortal from "./dialog-portal.svelte";
	import type { Snippet } from "svelte";
	import type { ComponentProps } from "svelte";
	import { m } from "#lib/paraglide/messages.js";

	let {
		ref = $bindable(null),
		class: className,
		portalProps,
		children,
		showCloseButton = true,
		...restProps
	}: WithoutChildrenOrChild<DialogPrimitive.ContentProps> & {
		portalProps?: WithoutChildrenOrChild<ComponentProps<typeof DialogPortal>>;
		children: Snippet;
		showCloseButton?: boolean;
	} = $props();
</script>

<DialogPortal {...portalProps}>
	<Dialog.Overlay />
	<DialogPrimitive.Content
		bind:ref
		data-slot="dialog-content"
		class={cn(
			"grid max-h-[calc(100dvh-2rem)] max-w-[calc(100%-2rem)] gap-6 overflow-y-auto overscroll-contain rounded-2xl border border-border bg-popover p-6 text-sm text-popover-foreground neu-float duration-100 sm:max-w-md data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95 fixed top-1/2 left-1/2 z-50 w-full -translate-x-1/2 -translate-y-1/2 outline-none max-sm:top-auto max-sm:bottom-0 max-sm:max-h-[calc(100dvh-1rem)] max-sm:max-w-none max-sm:translate-y-0 max-sm:rounded-b-none max-sm:border-x-0 max-sm:border-b-0",
			className
		)}
		{...restProps}
	>
		{@render children?.()}
		{#if showCloseButton}
			<DialogPrimitive.Close data-slot="dialog-close">
				{#snippet child({ props })}
					<Button variant="ghost" class="absolute top-4 right-4" size="icon-sm" {...props}>
						<XIcon  />
						<span class="sr-only">{m['mobile.close']()}</span>
					</Button>
				{/snippet}
			</DialogPrimitive.Close>
		{/if}
	</DialogPrimitive.Content>
</DialogPortal>

<style>
	:global([data-slot='dialog-content']) {
		padding-right: max(1.5rem, var(--safe-right));
		padding-left: max(1.5rem, var(--safe-left));
		transform-origin: center;
	}

	:global([data-slot='dialog-content'][data-open]) {
		animation: dialog-enter var(--duration-enter) var(--ease-enter) both;
	}

	:global([data-slot='dialog-content'][data-closed]) {
		animation: dialog-exit var(--duration-exit) var(--ease-exit) both;
	}

	@keyframes dialog-enter {
		from {
			opacity: 0;
			transform: translate(-50%, -48%) scale(0.98);
		}
		to {
			opacity: 1;
			transform: translate(-50%, -50%) scale(1);
		}
	}

	@keyframes dialog-exit {
		to {
			opacity: 0;
			transform: translate(-50%, -49%) scale(0.98);
		}
	}

	@media (max-width: 639px) {
		:global([data-slot='dialog-content']) {
			max-height: calc(100dvh - var(--safe-top) - 0.5rem);
			padding-bottom: calc(1.5rem + var(--safe-bottom));
			scroll-padding-bottom: var(--safe-bottom);
		}

		:global([data-slot='dialog-content'][data-open]) {
			animation-name: dialog-mobile-enter;
		}

		:global([data-slot='dialog-content'][data-closed]) {
			animation-name: dialog-mobile-exit;
		}

		@keyframes dialog-mobile-enter {
			from {
				opacity: 0;
				transform: translate(-50%, 24px);
			}
			to {
				opacity: 1;
				transform: translate(-50%, 0);
			}
		}

		@keyframes dialog-mobile-exit {
			to {
				opacity: 0;
				transform: translate(-50%, 16px);
			}
		}

		:global([data-slot='dialog-content'] [data-slot='dialog-close']) {
			top: 0.75rem;
			right: max(0.75rem, var(--safe-right));
			width: 44px;
			height: 44px;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		:global([data-slot='dialog-content']) {
			animation: none !important;
		}
	}
</style>
