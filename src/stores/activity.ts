import { defineStore } from "pinia";
import { ref } from "vue";
import type { ActivityEvent, ActivitySeverity } from "../types/activity";

const MAX_EVENTS = 50;

/**
 * Meaningful events from THIS session, recorded after the backend answered.
 * (No persistent history exists on the backend yet, so this is not saved.)
 */
export const useActivityStore = defineStore("activity", () => {
  const events = ref<ActivityEvent[]>([]);
  let counter = 0;

  function record(severity: ActivitySeverity, message: string) {
    counter += 1;
    events.value = [
      { id: `${Date.now()}-${counter}`, at: new Date().toISOString(), severity, message },
      ...events.value,
    ].slice(0, MAX_EVENTS);
  }

  return { events, record };
});
