import ReactMarkdown from 'react-markdown'

export function Markdown({ children }: { children: string }) {
  return (
    <div className="markdown prose prose-sm max-w-none">
      <ReactMarkdown>{children}</ReactMarkdown>
    </div>
  )
}
