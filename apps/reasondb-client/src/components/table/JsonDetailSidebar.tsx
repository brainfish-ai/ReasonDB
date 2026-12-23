import { useMemo } from 'react'
import { CircleNotch } from '@phosphor-icons/react'
import { CopyButton } from '@/components/ui/CopyButton'
import { Drawer } from '@/components/ui/Drawer'
import { SyntaxViewer } from '@/components/shared/SyntaxViewer'

interface JsonDetailSidebarProps {
  isOpen: boolean
  onClose: () => void
  title: string
  data: unknown
  path?: string
  isLoading?: boolean
}

export function JsonDetailSidebar({ isOpen, onClose, title, data, path, isLoading }: JsonDetailSidebarProps) {
  const json = useMemo(() => (data === undefined ? '' : JSON.stringify(data, null, 2)), [data])

  return (
    <Drawer
      open={isOpen}
      onClose={onClose}
      title={title}
      subtitle={path}
      actions={!isLoading && <CopyButton text={json} label="Copy JSON" />}
    >
      {isLoading ? (
        <div className="flex h-full items-center justify-center text-overlay-0">
          <CircleNotch size={18} className="animate-spin" aria-label="Loading" />
        </div>
      ) : (
        <SyntaxViewer content={json} language="json" lineNumbers={false} />
      )}
    </Drawer>
  )
}
