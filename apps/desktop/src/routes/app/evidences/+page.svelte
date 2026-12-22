
<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';

  interface GlobalEvidence {
    id: string;
    evidence_type:
      | 'file'
      | 'extracted_text'
      | 'image_analysis'
      | 'observation'
      | 'finding'
      | 'summary'
      | 'other';
    content_hash: string | null;
    summary: string;
    content_ref: string | null;
    status: 'verified' | 'stale' | 'archived';
    metadata: string | null;
    created_at: number;
    updated_at: number;
  }

  interface EvidenceSource {
    id: string;
    evidence_id: string;
    run_id: string | null;
    artifact_id: string | null;
    source_path: string | null;
    source_hash: string | null;
    source_type:
      | 'file'
      | 'tool_output'
      | 'agent_finding'
      | 'manual'
      | 'other';
    created_at: number;
  }

  let evidences = $state<GlobalEvidence[]>([]);
  let sources = $state<EvidenceSource[]>([]);

  let isLoading = $state(true);
  let error = $state('');

  let search = $state('');
  let typeFilter = $state('all');
  let statusFilter = $state('all');
  let sortBy = $state('recent');

  let currentPage = $state(1);
  const pageSize = 8;

  let selectedEvidence = $state<GlobalEvidence | null>(null);
  let showDetails = $state(false);

  onMount(() => {
    loadEvidences();
  });

  async function loadEvidences() {
    isLoading = true;
    error = '';

    try {
      const [evidenceData, sourceData] = await Promise.all([
        invoke<GlobalEvidence[]>('get_all_global_evidences'),
        invoke<EvidenceSource[]>('get_all_evidence_sources')
      ]);

      evidences = evidenceData;
      sources = sourceData;
    } catch (err) {
      console.error('Failed to load evidences:', err);
      error = `Could not load evidences: ${err}`;
    } finally {
      isLoading = false;
    }
  }

  function formatDate(timestamp: number): string {
    if (!timestamp) return 'Unknown';

    return new Intl.DateTimeFormat(undefined, {
      year: 'numeric',
      month: 'short',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit'
    }).format(new Date(timestamp * 1000));
  }

  function getSources(evidenceId: string): EvidenceSource[] {
    return sources.filter(
      source => source.evidence_id === evidenceId
    );
  }

  function getTypeLabel(type: string): string {
    return type.replaceAll('_', ' ');
  }

  function openDetails(evidence: GlobalEvidence) {
    selectedEvidence = evidence;
    showDetails = true;
  }

  function closeDetails() {
    showDetails = false;
    selectedEvidence = null;
  }

  let filteredEvidences = $derived.by(() => {
    const query = search.trim().toLowerCase();

    let result = evidences.filter(evidence => {
      const matchesSearch =
        !query ||
        evidence.id.toLowerCase().includes(query) ||
        evidence.summary.toLowerCase().includes(query) ||
        evidence.evidence_type.includes(query) ||
        (evidence.content_ref?.toLowerCase().includes(query) ?? false);

      const matchesType =
        typeFilter === 'all' ||
        evidence.evidence_type === typeFilter;

      const matchesStatus =
        statusFilter === 'all' ||
        evidence.status === statusFilter;

      return matchesSearch && matchesType && matchesStatus;
    });

    result = [...result].sort((a, b) => {
      if (sortBy === 'oldest') {
        return a.created_at - b.created_at;
      }

      if (sortBy === 'type') {
        return a.evidence_type.localeCompare(b.evidence_type);
      }

      return b.updated_at - a.updated_at;
    });

    return result;
  });

  let totalPages = $derived(
    Math.max(1, Math.ceil(filteredEvidences.length / pageSize))
  );

  let paginatedEvidences = $derived(
    filteredEvidences.slice(
      (currentPage - 1) * pageSize,
      currentPage * pageSize
    )
  );

  let verifiedCount = $derived(
    evidences.filter(e => e.status === 'verified').length
  );

  let staleCount = $derived(
    evidences.filter(e => e.status === 'stale').length
  );

  let archivedCount = $derived(
    evidences.filter(e => e.status === 'archived').length
  );

  let sourceCount = $derived(sources.length);

  $effect(() => {
    search;
    typeFilter;
    statusFilter;
    sortBy;
    currentPage = 1;
  });
</script>

<svelte:head>
  <title>Evidence Library</title>
  <meta
    name="description"
    content="Browse and manage forensic investigation evidence."
  />
</svelte:head>

<div class="evidences-page">
  <header class="page-header">
    <div>
      <h1>Evidence Library</h1>
      <p>Centralized evidence collected across your investigations.</p>
    </div>

    <button onclick={loadEvidences} disabled={isLoading}>
      ↻ Refresh
    </button>
  </header>

  <section class="overview">
    <div class="stat">
      <span>Total evidence</span>
      <strong>{evidences.length}</strong>
    </div>

    <div class="stat">
      <span>Verified</span>
      <strong>{verifiedCount}</strong>
    </div>

    <div class="stat">
      <span>Source records</span>
      <strong>{sourceCount}</strong>
    </div>
  </section>

  <section class="evidence-section">
    <div class="section-header">
      <div>
        <h2>All evidence</h2>
        <p>Browse evidence and its associated sources.</p>
      </div>
    </div>

    <div class="toolbar">
      <input
        type="search"
        placeholder="Search evidence..."
        aria-label="Search evidence"
        bind:value={search}
      />

      <select bind:value={typeFilter} aria-label="Filter by evidence type">
        <option value="all">All types</option>
        <option value="file">File</option>
        <option value="extracted_text">Extracted text</option>
        <option value="image_analysis">Image analysis</option>
        <option value="observation">Observation</option>
        <option value="finding">Finding</option>
        <option value="summary">Summary</option>
        <option value="other">Other</option>
      </select>

      <select bind:value={statusFilter} aria-label="Filter by status">
        <option value="all">All statuses</option>
        <option value="verified">Verified</option>
        <option value="stale">Stale</option>
        <option value="archived">Archived</option>
      </select>

      <select bind:value={sortBy} aria-label="Sort evidence">
        <option value="recent">Recently updated</option>
        <option value="oldest">Oldest first</option>
        <option value="type">Evidence type</option>
      </select>
    </div>

    <div class="evidence-list">
      {#if isLoading}
        <div class="empty-state">
          Loading evidence...
        </div>

      {:else if error}
        <div class="empty-state">
          <p>{error}</p>
          <button onclick={loadEvidences}>Try again</button>
        </div>

      {:else if filteredEvidences.length === 0}
        <div class="empty-state">
          <div>◈</div>
          <strong>
            {search ? 'No matching evidence' : 'No evidence found'}
          </strong>
          <p>
            {search
              ? 'Try adjusting your search or filters.'
              : 'Evidence collected during investigations will appear here.'}
          </p>
        </div>

      {:else}
        {#each paginatedEvidences as evidence (evidence.id)}
          <article class="evidence-card">
            <div class="evidence-main">
              <div class="evidence-icon">
                {#if evidence.evidence_type === 'file'}
                  ◫
                {:else if evidence.evidence_type === 'image_analysis'}
                  ▧
                {:else if evidence.evidence_type === 'finding'}
                  ◈
                {:else if evidence.evidence_type === 'observation'}
                  ◎
                {:else}
                  ≡
                {/if}
              </div>

              <div class="evidence-info">
                <div class="evidence-title">
                  <strong>
                    {getTypeLabel(evidence.evidence_type)}
                  </strong>

                  <span class="status" class:verified={evidence.status === 'verified'}
                    class:stale={evidence.status === 'stale'}
                    class:archived={evidence.status === 'archived'}>
                    {evidence.status}
                  </span>
                </div>

                <p>{evidence.summary}</p>

                <div class="evidence-meta">
                  <span>{formatDate(evidence.created_at)}</span>
                  <span>·</span>
                  <span>{getSources(evidence.id).length} sources</span>
                  <span>·</span>
                  <span>{evidence.id}</span>
                </div>
              </div>
            </div>

            <button
              class="details-button"
              onclick={() => openDetails(evidence)}
            >
              View details ↗
            </button>
          </article>
        {/each}
      {/if}
    </div>

    {#if !isLoading && !error && filteredEvidences.length > 0}
      <footer class="list-footer">
        <span>
          Showing {(currentPage - 1) * pageSize + 1}–
          {Math.min(currentPage * pageSize, filteredEvidences.length)}
          of {filteredEvidences.length}
        </span>

        <div class="pagination">
          <button
            disabled={currentPage === 1}
            onclick={() => currentPage--}
          >
            Previous
          </button>

          <span>{currentPage} / {totalPages}</span>

          <button
            disabled={currentPage >= totalPages}
            onclick={() => currentPage++}
          >
            Next
          </button>
        </div>
      </footer>
    {/if}
  </section>
</div>

{#if showDetails && selectedEvidence}
  <div
    class="dialog-backdrop"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) {
        closeDetails();
      }
    }}
  >
    <section
      class="details-dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="dialog-title"
    >
      <header class="dialog-header">
        <div>
          <span>EVIDENCE DETAILS</span>
          <h2 id="dialog-title">
            {getTypeLabel(selectedEvidence.evidence_type)}
          </h2>
        </div>

        <button
          class="close-button"
          onclick={closeDetails}
          aria-label="Close dialog"
        >
          ×
        </button>
      </header>

      <div class="dialog-content">
        <div class="detail-status">
          <span class="status"
            class:verified={selectedEvidence.status === 'verified'}
            class:stale={selectedEvidence.status === 'stale'}
            class:archived={selectedEvidence.status === 'archived'}>
            {selectedEvidence.status}
          </span>
        </div>

        <div class="detail-group">
          <label>Summary</label>
          <p>{selectedEvidence.summary}</p>
        </div>

        <div class="detail-grid">
          <div class="detail-group">
            <label>Evidence ID</label>
            <span>{selectedEvidence.id}</span>
          </div>

          <div class="detail-group">
            <label>Content hash</label>
            <span>{selectedEvidence.content_hash || 'Not available'}</span>
          </div>

          <div class="detail-group">
            <label>Created</label>
            <span>{formatDate(selectedEvidence.created_at)}</span>
          </div>

          <div class="detail-group">
            <label>Last updated</label>
            <span>{formatDate(selectedEvidence.updated_at)}</span>
          </div>
        </div>

        {#if selectedEvidence.content_ref}
          <div class="detail-group">
            <label>Content reference</label>
            <span>{selectedEvidence.content_ref}</span>
          </div>
        {/if}

        <div class="detail-group">
          <label>Metadata</label>
          <pre>{selectedEvidence.metadata || 'No metadata available.'}</pre>
        </div>

        <div class="sources-section">
          <div class="sources-heading">
            <h3>Evidence sources</h3>
            <span>{getSources(selectedEvidence.id).length}</span>
          </div>

          {#if getSources(selectedEvidence.id).length === 0}
            <p>No source records available.</p>
          {:else}
            {#each getSources(selectedEvidence.id) as source (source.id)}
              <div class="source-card">
                <div class="source-top">
                  <strong>{getTypeLabel(source.source_type)}</strong>
                  <span>{formatDate(source.created_at)}</span>
                </div>

                {#if source.source_path}
                  <p>{source.source_path}</p>
                {/if}

                <div class="source-meta">
                  {#if source.run_id}
                    <span>Run: {source.run_id}</span>
                  {/if}

                  {#if source.artifact_id}
                    <span>Artifact: {source.artifact_id}</span>
                  {/if}
                </div>

                {#if source.source_hash}
                  <small>Hash: {source.source_hash}</small>
                {/if}
              </div>
            {/each}
          {/if}
        </div>
      </div>

      <footer class="dialog-footer">
        <button onclick={closeDetails}>Close</button>
      </footer>
    </section>
  </div>
{/if}


<style>
  :global(*) {
    box-sizing: border-box;
  }

  :global(body) {
    margin: 0;
    background: #faf9f6;
    color: #302f2a;
    font-family:
      Inter,
      -apple-system,
      BlinkMacSystemFont,
      'Segoe UI',
      sans-serif;
  }

  :global(button),
  :global(input),
  :global(select) {
    font: inherit;
  }

  :global(button) {
    cursor: pointer;
  }

  :global(button:disabled),
  :global(select:disabled) {
    opacity: 0.5;
    cursor: not-allowed;
  }

  /* Page */

  .evidences-page {
    width: 100%;
    max-width: 1440px;
    margin: 0 auto;
    padding: 12px 16px 20px;
    color: #302f2a;
  }

  /* Header */

  .page-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 22px;
    padding-bottom: 10px;
    border-bottom: 1px solid #eae7df;
  }

  h1 {
    margin: 0;
    font-family: Georgia, 'Times New Roman', serif;
    font-size: 34px;
    font-weight: 400;
    letter-spacing: -0.8px;
  }

  .page-header p,
  .section-header p {
    color: #89867e;
    font-size: 12px;
    line-height: 1.6;
  }

  .page-header p {
    max-width: 560px;
    margin: 8px 0 0;
  }

  /* Buttons */

  .refresh-button,
  .details-button {
    min-height: 34px;
    padding: 7px 12px;
    border: 1px solid #e5e2db;
    border-radius: 6px;
    background: #fffefa;
    color: #555249;
    font-size: 11px;
    transition: all 0.15s ease;
  }

  .refresh-button:hover:not(:disabled),
  .details-button:hover {
    border-color: #34332e;
    background: #f4f2ec;
    color: #34332e;
  }

  /* Overview */

  .overview {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
    margin-bottom: 25px;
  }

  .stat {
    padding: 13px 15px;
    border: 1px solid #e8e5de;
    border-radius: 7px;
    background: #fffefa;
  }

  .stat span {
    display: block;
    margin-bottom: 7px;
    color: #89867e;
    font-size: 10px;
  }

  .stat strong {
    color: #393832;
    font-size: 21px;
    font-weight: 550;
    font-variant-numeric: tabular-nums;
  }

  /* Evidence Section */

  .evidence-section {
    width: 100%;
    min-width: 0;
  }

  .section-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 10px;
  }

  .section-header h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  .section-header p {
    margin: 5px 0 0;
    font-size: 11px;
  }

  /* Toolbar */

  .toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 13px;
  }

  .toolbar input,
  .toolbar select {
    min-height: 35px;
    padding: 7px 10px;
    border: 1px solid #e5e2db;
    border-radius: 6px;
    outline: none;
    background: #fffefa;
    color: #555249;
    font-size: 11px;
  }

  .toolbar input {
    width: 340px;
    max-width: 100%;
    flex: 1;
  }

  .toolbar input::placeholder {
    color: #a09c92;
  }

  .toolbar input:focus,
  .toolbar select:focus {
    border-color: #34332e;
    outline: 2px solid rgba(139, 92, 246, 0.12);
  }

  /* Evidence List */

  .evidence-list {
    width: 100%;
    overflow: hidden;
    border: 1px solid #e8e5de;
    border-radius: 7px;
    background: #fffefa;
  }

  .evidence-card {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 14px;
    min-height: 75px;
    padding: 11px 14px;
    border-bottom: 1px solid #efede7;
    transition: background 0.15s ease;
  }

  .evidence-card:last-child {
    border-bottom: 0;
  }

  .evidence-card:hover {
    background: #f9f8f4;
  }

  .evidence-main {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
  }

  /* Evidence Icon */

  .evidence-icon {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 35px;
    border: 1px solid #e5e2db;
    border-radius: 5px;
    background: #f4f2ec;
    color: #34332e;
    font-size: 16px;
  }

  .evidence-info {
    min-width: 0;
  }

  .evidence-title {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .evidence-title strong {
    color: #393832;
    font-size: 12px;
    font-weight: 600;
    text-transform: capitalize;
  }

  .evidence-info p {
    overflow: hidden;
    margin: 5px 0;
    color: #69665e;
    font-size: 11px;
    line-height: 1.5;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .evidence-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    color: #89867d;
    font-size: 10px;
  }

  .evidence-id {
    overflow: hidden;
    max-width: 180px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Status */

  .status {
    display: inline-flex;
    align-items: center;
    padding: 3px 8px;
    border: 1px solid #e5e2db;
    border-radius: 20px;
    background: #f4f2ec;
    color: #69665e;
    font-size: 9px;
    font-weight: 550;
    text-transform: capitalize;
  }

  .status.verified {
    border-color: #d9e9dc;
    background: #edf5ed;
    color: #47734e;
  }

  .status.stale {
    border-color: #eee2c8;
    background: #faf4e7;
    color: #94733b;
  }

  .status.archived {
    border-color: #e5e2db;
    background: #f1f0ed;
    color: #89867d;
  }

  /* Details Button */

  .details-button {
    flex-shrink: 0;
  }

  /* Empty and Loading States */

  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    min-height: 170px;
    padding: 24px 16px;
    color: #89867d;
    font-size: 12px;
    text-align: center;
  }

  .empty-state strong {
    margin-bottom: 6px;
    color: #393832;
    font-size: 13px;
    font-weight: 600;
  }

  .empty-state p {
    max-width: 420px;
    margin: 0 0 12px;
    line-height: 1.6;
  }

  /* Footer and Pagination */

  .list-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-top: 12px;
    color: #89867d;
    font-size: 10px;
  }

  .pagination {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 7px;
  }

  .pagination button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: 29px;
    padding: 5px 10px;
    border: 1px solid #e5e2db;
    border-radius: 5px;
    background: #fffefa;
    color: #69665e;
    font-size: 10px;
    transition: all 0.15s ease;
  }

  .pagination button:hover:not(:disabled) {
    border-color: #dedbd3;
    background: #f4f2ec;
    color: #34332e;
  }

  /* Details Dialog */

  .dialog-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1000;
    display: grid;
    place-items: center;
    padding: 20px;
    background: rgba(35, 33, 28, 0.35);
    backdrop-filter: blur(2px);
  }

  .details-dialog {
    display: flex;
    flex-direction: column;
    width: min(620px, 100%);
    max-height: 85vh;
    overflow: hidden;
    border: 1px solid #e5e2db;
    border-radius: 9px;
    background: #fffefa;
    box-shadow: 0 15px 45px rgba(48, 47, 42, 0.15);
  }

  .dialog-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 17px 19px;
    border-bottom: 1px solid #eae7df;
  }

  .dialog-header h2 {
    margin: 5px 0 0;
    color: #302f2a;
    font-family: Georgia, 'Times New Roman', serif;
    font-size: 22px;
    font-weight: 400;
    text-transform: capitalize;
  }

  .dialog-header > div > span {
    color: #89867d;
    font-size: 9px;
    font-weight: 600;
    letter-spacing: 0.8px;
  }

  .close-button {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border: 1px solid #e5e2db;
    border-radius: 5px;
    background: #fffefa;
    color: #69665e;
    font-size: 19px;
  }

  .close-button:hover {
    background: #f4f2ec;
    color: #302f2a;
  }

  .dialog-content {
    overflow-y: auto;
    padding: 18px 19px;
  }

  .detail-status {
    margin-bottom: 16px;
  }

  .detail-group {
    min-width: 0;
    margin-bottom: 16px;
  }

  .detail-group label {
    display: block;
    margin-bottom: 6px;
    color: #89867d;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.2px;
    text-transform: uppercase;
  }

  .detail-group p,
  .detail-group span {
    color: #555249;
    font-size: 11px;
    line-height: 1.6;
    overflow-wrap: anywhere;
  }

  .detail-group p {
    margin: 0;
  }

  .detail-group pre {
    overflow-x: auto;
    margin: 0;
    padding: 11px;
    border: 1px solid #eae7df;
    border-radius: 6px;
    background: #f7f6f1;
    color: #555249;
    font-family: 'SFMono-Regular', Consolas, monospace;
    font-size: 10px;
    line-height: 1.6;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .detail-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }

  /* Sources */

  .sources-section {
    margin-top: 8px;
    padding-top: 16px;
    border-top: 1px solid #eae7df;
  }

  .sources-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 12px;
  }

  .sources-heading h3 {
    margin: 0;
    color: #393832;
    font-size: 12px;
    font-weight: 600;
  }

  .sources-heading span {
    color: #89867d;
    font-size: 10px;
  }

  .source-card {
    margin-bottom: 8px;
    padding: 11px;
    border: 1px solid #eae7df;
    border-radius: 6px;
    background: #faf9f6;
  }

  .source-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .source-top strong {
    color: #393832;
    font-size: 11px;
    font-weight: 600;
    text-transform: capitalize;
  }

  .source-top span,
  .source-card small {
    color: #89867d;
    font-size: 9px;
  }

  .source-card > p {
    margin: 8px 0;
    color: #69665e;
    font-size: 10px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }

  .source-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    color: #89867d;
    font-size: 10px;
  }

  .source-card small {
    display: block;
    margin-top: 8px;
    overflow-wrap: anywhere;
  }

  .sources-section > p {
    color: #89867d;
    font-size: 11px;
  }

  /* Dialog Footer */

  .dialog-footer {
    display: flex;
    justify-content: flex-end;
    padding: 12px 19px;
    border-top: 1px solid #eae7df;
  }

  /* Accessibility */

  :global(button:focus-visible),
  :global(input:focus-visible),
  :global(select:focus-visible) {
    outline: 2px solid #34332e;
    outline-offset: 2px;
  }

  /* Responsive */

  @media (max-width: 800px) {
    .toolbar {
      flex-wrap: wrap;
    }

    .toolbar input {
      flex-basis: 100%;
    }

    .toolbar select {
      flex: 1;
      min-width: 110px;
    }
  }

  @media (max-width: 650px) {
    .evidences-page {
      padding: 8px 8px 16px;
    }

    .page-header h1 {
      font-size: 29px;
    }

    .overview {
      gap: 6px;
    }

    .stat {
      padding: 10px;
    }

    .stat strong {
      font-size: 18px;
    }

    .evidence-card {
      align-items: flex-start;
      gap: 10px;
      padding: 11px;
    }

    .evidence-main {
      gap: 8px;
    }

    .evidence-info p {
      white-space: normal;
    }

    .evidence-id {
      max-width: 110px;
    }

    .details-button {
      padding: 6px 8px;
      font-size: 10px;
    }

    .list-footer {
      align-items: flex-start;
      flex-direction: column;
    }

    .detail-grid {
      grid-template-columns: 1fr;
      gap: 0;
    }

    .dialog-backdrop {
      padding: 10px;
    }

    .details-dialog {
      max-height: 90vh;
    }
  }

  /* Reduced Motion */

  @media (prefers-reduced-motion: reduce) {
    :global(*) {
      scroll-behavior: auto !important;
      transition: none !important;
      animation: none !important;
    }
  }
</style>
