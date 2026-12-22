<!-- The tasks beside the calendar. -->
<script lang="ts">
  import { app } from '../lib/app.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
  import TaskLists from './TaskLists.svelte'
</script>

<section class="surface" aria-label={t('section.tasks')}>
  <header>
    <h1>{t('section.tasks')}</h1>
    <IconButton icon="close" label={t('tasks.hide')} onclick={() => (app.prefs.tasksOpen = false)} />
  </header>
  <div class="lists"><TaskLists /></div>
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  header {
    display: flex;
    align-items: center;
    height: 60px;
    padding: 0 12px 0 20px;
  }

  h1 {
    flex: 1;
    font-weight: 500;
    font-size: 20px;
  }

  .lists {
    flex: 1;
    min-height: 0;
    padding: 0 10px 16px;
    overflow-y: auto;
  }
</style>
