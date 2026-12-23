import { Fragment, type ReactElement, type ReactNode } from 'react'
import * as ContextMenuPrimitive from '@radix-ui/react-context-menu'
import * as DropdownMenuPrimitive from '@radix-ui/react-dropdown-menu'
import { DotsThree } from '@phosphor-icons/react'
import { cn } from '@/lib/utils'
import { IconButton } from './IconButton'

export interface MenuAction {
  label: string
  onSelect: () => void
  disabled?: boolean
  destructive?: boolean
  /** Draws a divider above this item. */
  separated?: boolean
}

const contentClass = cn(
  'z-50 min-w-40 rounded-md border border-border bg-popover p-1 text-[13px] text-text shadow-lg',
)

const itemClass = (action: MenuAction) =>
  cn(
    'flex h-7 cursor-default select-none items-center rounded px-2 outline-none',
    'data-[highlighted]:bg-surface-1 data-[disabled]:opacity-40',
    action.destructive && 'text-red',
  )

/** Wraps a row so right-click (or the menu key) opens its actions at the pointer. */
export function ContextMenu({ actions, children }: { actions: MenuAction[]; children: ReactNode }) {
  return (
    <ContextMenuPrimitive.Root modal={false}>
      <ContextMenuPrimitive.Trigger asChild>{children}</ContextMenuPrimitive.Trigger>
      <ContextMenuPrimitive.Portal>
        <ContextMenuPrimitive.Content className={contentClass} collisionPadding={8}>
          {actions.map((action) => (
            <Fragment key={action.label}>
              {action.separated && <ContextMenuPrimitive.Separator className="-mx-1 my-1 h-px bg-border" />}
              <ContextMenuPrimitive.Item
                className={itemClass(action)}
                disabled={action.disabled}
                onSelect={action.onSelect}
              >
                {action.label}
              </ContextMenuPrimitive.Item>
            </Fragment>
          ))}
        </ContextMenuPrimitive.Content>
      </ContextMenuPrimitive.Portal>
    </ContextMenuPrimitive.Root>
  )
}

interface MenuButtonProps {
  label: string
  actions: MenuAction[]
  className?: string
  children?: ReactElement
}

/** Overflow button that opens the same actions as the row's context menu. */
export function MenuButton({ label, actions, className, children }: MenuButtonProps) {
  return (
    <DropdownMenuPrimitive.Root modal={false}>
      <DropdownMenuPrimitive.Trigger asChild>
        {children ?? (
          <IconButton label={label} size="sm" className={className}>
            <DotsThree size={16} weight="bold" aria-hidden="true" />
          </IconButton>
        )}
      </DropdownMenuPrimitive.Trigger>
      <DropdownMenuPrimitive.Portal>
        <DropdownMenuPrimitive.Content className={contentClass} align="end" sideOffset={4} collisionPadding={8}>
          {actions.map((action) => (
            <Fragment key={action.label}>
              {action.separated && <DropdownMenuPrimitive.Separator className="-mx-1 my-1 h-px bg-border" />}
              <DropdownMenuPrimitive.Item
                className={itemClass(action)}
                disabled={action.disabled}
                onSelect={action.onSelect}
              >
                {action.label}
              </DropdownMenuPrimitive.Item>
            </Fragment>
          ))}
        </DropdownMenuPrimitive.Content>
      </DropdownMenuPrimitive.Portal>
    </DropdownMenuPrimitive.Root>
  )
}
