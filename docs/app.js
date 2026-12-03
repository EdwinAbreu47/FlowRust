const FLOWRUST_EXAMPLES = {
  entity: {
    fr: `@table("users")
entity User {
    @primary_key
    id: int
    @unique
    email: str
    @has_many(entity = "Task")
    tasks: list[Task]
}

@table("tasks")
entity Task {
    @primary_key
    id: int
    title: str
    owner_id: int
    @belongs_to(entity = "User", from = "owner_id", to = "id")
    owner: Option[User]
}`,
    rs: `pub mod task {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "tasks")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub title: String,
        pub owner_id: i64,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {
        #[sea_orm(belongs_to = "super::user::Entity", from = "Column::OwnerId", to = "super::user::Column::Id")]
        Owner,
    }
}`
  },
  validation: {
    fr: `struct CreateTaskDto {
    @min_len(3)
    @max_len(120)
    title: str
}

impl CreateTaskDto {
    fn validate(ref self) -> Result[(), ApiError] {
        if self.title.trim() == "reserved" {
            return Err(ApiError.validation("title", "Title cannot be 'reserved'"))
        }
        return Ok(())
    }
}`,
    rs: `#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTaskDto {
    pub title: String,
}

impl Validatable for CreateTaskDto {
    fn validate(&self) -> Result<(), ApiError> {
        if self.title.trim().chars().count() < 3 {
            return Err(ApiError::validation("title", "Must be at least 3 characters"));
        }
        if self.title.trim().chars().count() > 120 {
            return Err(ApiError::validation("title", "Must be at most 120 characters"));
        }
        if self.title.trim() == "reserved" {
            return Err(ApiError::validation("title", "Title cannot be 'reserved'"));
        }
        Ok(())
    }
}`
  },
  mediator: {
    fr: `struct CreateTaskCmd {
    title: str
    owner_id: int
}

impl Command for CreateTaskCmd {
    type Response = TaskResponseDto
}

struct CreateTaskHandler {
    db: Arc[DatabaseConnection]
}

impl CommandHandler[CreateTaskCmd] for CreateTaskHandler {
    async fn handle(ref self, cmd: CreateTaskCmd) -> Result[TaskResponseDto, ApiError] {
        let active = TaskActiveModel {
            title: Set(cmd.title),
            completed: Set(false),
            owner_id: Set(cmd.owner_id),
            ..Default.default()
        }
        let saved = active.insert(self.db.as_ref()).await?
        return Ok(TaskResponseDto { id: saved.id, title: saved.title, completed: saved.completed, owner_id: saved.owner_id })
    }
}`,
    rs: `#[async_trait]
impl CommandHandler<CreateTaskCmd> for CreateTaskHandler {
    async fn handle(&self, cmd: CreateTaskCmd) -> Result<TaskResponseDto, ApiError> {
        let active = TaskActiveModel {
            title: Set(cmd.title),
            completed: Set(false),
            owner_id: Set(cmd.owner_id),
            ..Default.default()
        };
        let saved = active.insert(self.db.as_ref()).await?;
        Ok(TaskResponseDto {
            id: saved.id,
            title: saved.title,
            completed: saved.completed,
            owner_id: saved.owner_id,
        })
    }
}`
  },
  security: {
    fr: `@group("/api/v1/tasks")
mod tasks_routes {
    @delete("/{id}")
    @require_role("admin", "member")
    async fn delete_task(
        auth: AuthUser,
        State(ref state): State[AppState],
        Path(id): Path[int]
    ) -> Result[StatusCode, ApiError] {
        Task.delete_by_id(id).exec(state.db.as_ref()).await?
        return Ok(StatusCode.NO_CONTENT)
    }
}`,
    rs: `pub mod tasks_routes {
    use super::*;

    pub async fn delete_task(
        auth: AuthUser,
        State(state): State<AppState>,
        Path(id): Path<i64>,
    ) -> Result<StatusCode, ApiError> {
        require_any_role(&auth, &["admin", "member"])?;
        Task::delete_by_id(id).exec(state.db.as_ref()).await?;
        Ok(StatusCode::NO_CONTENT)
    }

    pub fn router() -> Router<AppState> {
        Router::new().route("/{id}", delete(delete_task))
    }
}`
  },
  enum_match: {
    fr: `import "dtos/task_dto.fr"

enum TaskPriority {
    Low,
    Medium,
    High,
}

fn priority_label(p: TaskPriority) -> str {
    let labels = ["baja", "media", "alta"]
    match p {
        TaskPriority.Low => return labels[0]
        TaskPriority.Medium => return labels[1]
        TaskPriority.High => return labels[2]
    }
}`,
    rs: `#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskPriority {
    Low,
    Medium,
    High,
}

fn priority_label(p: TaskPriority) -> String {
    let labels = vec!["baja", "media", "alta"];
    match p {
        TaskPriority::Low => return labels[0],
        TaskPriority::Medium => return labels[1],
        TaskPriority::High => return labels[2],
    }
}`
  },
  fluent: {
    fr: `struct CreateNoteDto {
    @min_len(3)
    @max_len(120)
    title: str
    @not_empty
    content: str
}

validator CreateNoteValidator for CreateNoteDto {
    rule_for(title)
        .not_empty()
        .min_len(3)
        .max_len(120)
        .with_message("El título debe tener entre 3 y 120 caracteres")

    rule_for(content)
        .not_empty()
        .must(|c| not c.contains("spam"), "Sin spam")
}`,
    rs: `pub struct CreateNoteValidator;

impl Validatable for CreateNoteDto {
    fn validate(&self) -> Result<(), ApiError> {
        let mut __validator = FluentValidator::new();
        __validator.rule_for("title", &self.title)
            .not_empty()
            .min_len(3)
            .max_len(120)
            .with_message("El título debe tener entre 3 y 120 caracteres");
        __validator.rule_for("content", &self.content)
            .not_empty()
            .must(|c| !(c.contains("spam")), "Sin spam");
        __validator.finish()
    }
}`
  }
};

function escapeHtml(str) {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

const KEYWORDS = new Set([
  'entity', 'struct', 'enum', 'interface', 'impl', 'mod', 'import', 'test', 'fn', 'async', 'await',
  'let', 'mut', 'ref', 'return', 'if', 'else', 'for', 'in', 'while',
  'and', 'or', 'not', 'true', 'false', 'type', 'pub', 'use', 'match', 'self'
]);

const PRIMITIVE_TYPES = new Set([
  'int', 'float', 'str', 'bool', 'list', 'map', 'i64', 'i32', 'u64', 'f64', 'usize',
  'String', 'Vec', 'HashMap', 'Option', 'Result', 'Arc', 'Ok', 'Err', 'Some', 'None',
  'Set', 'Default'
]);

/**
 * Tokenizador seguro de sintaxis para FlowRust, Rust, JSON y CLI.
 */
function highlightCode(code, lang = '') {
  const lowerLang = (lang || '').toLowerCase();
  let i = 0;
  let out = '';
  const n = code.length;

  while (i < n) {
    const ch = code[i];

    // Comentarios // o # (en FlowRust y CLI)
    if ((ch === '/' && code[i + 1] === '/') || (ch === '#' && code[i + 1] !== '[' && code[i + 1] !== '!')) {
      let j = i;
      while (j < n && code[j] !== '\n') j++;
      out += `<span class="tok-comment">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Atributos Rust #[...] o #![...]
    if (ch === '#' && (code[i + 1] === '[' || code[i + 1] === '!')) {
      let j = i;
      while (j < n && code[j] !== '\n') j++;
      out += `<span class="tok-attr">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Atributos FlowRust @...
    if (ch === '@') {
      let j = i + 1;
      while (j < n && /[a-zA-Z0-9_]/.test(code[j])) j++;
      out += `<span class="tok-attr">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // f-strings f"..." o cadenas normales "..."
    if ((ch === 'f' && code[i + 1] === '"') || ch === '"') {
      let j = ch === 'f' ? i + 2 : i + 1;
      while (j < n) {
        if (code[j] === '\\') {
          j += 2;
          continue;
        }
        if (code[j] === '"') {
          j++;
          break;
        }
        j++;
      }
      out += `<span class="tok-str">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Números
    if (/[0-9]/.test(ch) && (i === 0 || !/[a-zA-Z0-9_]/.test(code[i - 1]))) {
      let j = i;
      while (j < n && /[0-9._]/.test(code[j])) j++;
      out += `<span class="tok-num">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Identificadores, palabras clave, macros y tipos
    if (/[a-zA-Z_]/.test(ch)) {
      let j = i + 1;
      while (j < n && /[a-zA-Z0-9_]/.test(code[j])) j++;
      const word = code.slice(i, j);

      if (code[j] === '!' && lowerLang !== 'json') {
        out += `<span class="tok-attr">${escapeHtml(word + '!')}</span>`;
        i = j + 1;
        continue;
      }

      if (KEYWORDS.has(word)) {
        out += `<span class="tok-kw">${escapeHtml(word)}</span>`;
      } else if (PRIMITIVE_TYPES.has(word) || /^[A-Z][a-zA-Z0-9_]*$/.test(word)) {
        out += `<span class="tok-type">${escapeHtml(word)}</span>`;
      } else {
        out += escapeHtml(word);
      }
      i = j;
      continue;
    }

    // Operadores llamativos (->, ::, =>)
    if ((ch === '-' && code[i + 1] === '>') || (ch === ':' && code[i + 1] === ':') || (ch === '=' && code[i + 1] === '>')) {
      out += `<span class="tok-op">${escapeHtml(code.slice(i, i + 2))}</span>`;
      i += 2;
      continue;
    }

    out += escapeHtml(ch);
    i++;
  }

  return out;
}

function attachCopyHandler(btn, getText) {
  if (!btn) return;
  btn.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(getText());
      const prev = btn.textContent;
      btn.textContent = 'Copiado ✓';
      btn.classList.add('copied');
      setTimeout(() => {
        btn.textContent = prev;
        btn.classList.remove('copied');
      }, 1400);
    } catch {
      btn.textContent = 'Error';
    }
  });
}

function initLandingComparator() {
  const frCode = document.getElementById('code-fr');
  const rsCode = document.getElementById('code-rs');
  const cliCode = document.getElementById('code-cli');
  const buttons = document.querySelectorAll('.tab-btn');

  if (cliCode) {
    const rawCli = cliCode.textContent.trim();
    cliCode.innerHTML = highlightCode(rawCli, 'cli');
    attachCopyHandler(document.getElementById('copy-cli'), () => rawCli);
  }

  if (!frCode || !rsCode || !buttons.length) return;

  let currentFr = '';
  let currentRs = '';

  function selectTab(key) {
    const ex = FLOWRUST_EXAMPLES[key];
    if (!ex) return;
    currentFr = ex.fr;
    currentRs = ex.rs;
    frCode.innerHTML = highlightCode(ex.fr, 'flowrust');
    rsCode.innerHTML = highlightCode(ex.rs, 'rust');
    buttons.forEach(b => b.classList.toggle('active', b.dataset.tab === key));
  }

  attachCopyHandler(document.getElementById('copy-fr'), () => currentFr);
  attachCopyHandler(document.getElementById('copy-rs'), () => currentRs);

  buttons.forEach(btn => {
    btn.addEventListener('click', () => selectTab(btn.dataset.tab));
  });
  selectTab('entity');
}

function inlineFormat(text) {
  let out = escapeHtml(text);
  out = out.replace(/`([^`]+)`/g, '<code>$1</code>');
  out = out.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  out = out.replace(/\[([^\]]+)\]\(([^)]+)\)/g, '<a href="$2">$1</a>');
  return out;
}

function renderMarkdown(md) {
  const lines = md.replace(/\r\n/g, '\n').split('\n');
  let html = '';
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    if (line.startsWith('```')) {
      const lang = line.slice(3).trim() || 'text';
      i++;
      const codeLines = [];
      while (i < lines.length && !lines[i].startsWith('```')) {
        codeLines.push(lines[i]);
        i++;
      }
      i++;
      const rawCode = codeLines.join('\n');
      const highlighted = highlightCode(rawCode, lang);
      html += `<div class="doc-code-wrap"><div class="doc-code-bar"><span>${escapeHtml(lang)}</span><button class="copy-btn doc-copy-btn" type="button">Copiar</button></div><pre><code class="lang-${escapeHtml(lang)}">${highlighted}</code></pre></div>`;
      continue;
    }

    if (line.startsWith('|') && i + 1 < lines.length && lines[i + 1].trim().startsWith('|---')) {
      const headers = line.split('|').slice(1, -1).map(s => s.trim());
      i += 2;
      html += '<table><thead><tr>' + headers.map(h => `<th>${inlineFormat(h)}</th>`).join('') + '</tr></thead><tbody>';
      while (i < lines.length && lines[i].startsWith('|')) {
        const cols = lines[i].split('|').slice(1, -1).map(s => s.trim());
        html += '<tr>' + cols.map(c => `<td>${inlineFormat(c)}</td>`).join('') + '</tr>';
        i++;
      }
      html += '</tbody></table>';
      continue;
    }

    if (line.startsWith('# ')) {
      html += `<h1>${inlineFormat(line.slice(2))}</h1>`;
    } else if (line.startsWith('## ')) {
      html += `<h2>${inlineFormat(line.slice(3))}</h2>`;
    } else if (line.startsWith('### ')) {
      html += `<h3>${inlineFormat(line.slice(4))}</h3>`;
    } else if (line.startsWith('> ')) {
      html += `<blockquote>${inlineFormat(line.slice(2))}</blockquote>`;
    } else if (line.trim() === '---') {
      html += '<hr style="border:0;border-top:1px solid var(--border);margin:20px 0;">';
    } else if (/^\s*-\s+\[x\]\s+/.test(line)) {
      html += `<div><span class="check-done">✓</span>${inlineFormat(line.replace(/^\s*-\s+\[x\]\s+/, ''))}</div>`;
    } else if (/^\s*-\s+\[ \]\s+/.test(line)) {
      html += `<div><span class="check-todo">○</span>${inlineFormat(line.replace(/^\s*-\s+\[ \]\s+/, ''))}</div>`;
    } else if (/^\s*[-*]\s+/.test(line) || /^\s*\d+\.\s+/.test(line)) {
      html += `<div style="padding-left:14px;">• ${inlineFormat(line.replace(/^\s*(?:[-*]|\d+\.)\s+/, ''))}</div>`;
    } else if (line.trim() === '') {
      html += '<div style="height:8px;"></div>';
    } else {
      html += `<p>${inlineFormat(line)}</p>`;
    }
    i++;
  }
  return html;
}

function initDocsPortal() {
  const nav = document.getElementById('docs-nav');
  const view = document.getElementById('docs-view');
  if (!nav || !view || !Array.isArray(window.FLOWRUST_SPECS)) return;

  const specs = window.FLOWRUST_SPECS;
  function selectSpec(slug) {
    const spec = specs.find(s => s.slug === slug) || specs[0];
    if (!spec) return;
    view.innerHTML = renderMarkdown(spec.content);
    view.querySelectorAll('.doc-copy-btn').forEach(btn => {
      const codeEl = btn.closest('.doc-code-wrap')?.querySelector('code');
      if (codeEl) {
        attachCopyHandler(btn, () => codeEl.textContent || '');
      }
    });
    nav.querySelectorAll('.doc-nav-item').forEach(btn => {
      btn.classList.toggle('active', btn.dataset.slug === spec.slug);
    });
    window.location.hash = spec.slug;
  }

  nav.innerHTML = '<h4>Especificaciones</h4>';
  specs.forEach(spec => {
    const btn = document.createElement('button');
    btn.className = 'doc-nav-item';
    btn.dataset.slug = spec.slug;
    btn.textContent = spec.title;
    btn.addEventListener('click', () => selectSpec(spec.slug));
    nav.appendChild(btn);
  });

  const initial = window.location.hash.replace('#', '') || specs[0]?.slug;
  selectSpec(initial);
}

document.addEventListener('DOMContentLoaded', () => {
  initLandingComparator();
  initDocsPortal();
});
