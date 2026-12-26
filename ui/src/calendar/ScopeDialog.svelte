<!-- Asks which dates of a series a change or a deletion concerns. -->
<script lang="ts">
  import Dialog from '../lib/Dialog.svelte'
  import { t } from '../lib/i18n'
  import type { Question, Scope } from './calendar.svelte'

  let { question }: { question: Question } = $props()

  // svelte-ignore state_referenced_locally
  let scope = $state<Scope | undefined>(question.scopes[0])
  const heading = $derived(t(question.isDeletion ? 'series.delete' : 'series.edit'))
  const texts = { one: 'series.one', following: 'series.following', all: 'series.all' } as const
</script>

<Dialog label={heading} width={360} onclose={() => question.answer(undefined)}>
  <form
    onsubmit={(submit) => {
      submit.preventDefault()
      question.answer(scope)
    }}
  >
    <h2>{heading}</h2>
    <div role="radiogroup" aria-label={heading}>
      {#each question.scopes as one (one)}
        <label><input type="radio" value={one} bind:group={scope} />{t(texts[one])}</label>
      {/each}
    </div>
    <footer>
      <button type="button" class="button text" onclick={() => question.answer(undefined)}>
        {t('action.cancel')}
      </button>
      <button type="submit" class="button filled">{t('action.ok')}</button>
    </footer>
  </form>
</Dialog>

<style>
  form {
    display: grid;
    gap: 16px;
  }

  h2 {
    font-size: 18px;
  }

  label {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 44px;
  }

  input {
    width: 18px;
    height: 18px;
    margin: 0;
    accent-color: var(--primary);
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
