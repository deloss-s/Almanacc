<script lang="ts">
  import MonthPicker from '../lib/MonthPicker.svelte'
  import { calendar, visibleDays } from './calendar.svelte'
</script>

<div>
  <MonthPicker
    selected={calendar.date}
    now={calendar.now}
    marked={visibleDays()}
    onpick={(day) => (calendar.date = day)}
  />
</div>

<style>
  div {
    max-width: 280px;
    margin-top: 20px;
    padding: 0 8px;
  }
</style>
