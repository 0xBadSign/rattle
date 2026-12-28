-- SPDX-License-Identifier: Apache-2.0
import Darwin.Write.Entry

/-! The linked entry tail transfers control to C exit. The terminal service
assumption is separate from the five machine steps and supplies no return state. -/
open A64 Darwin.Call Darwin.Write
set_option maxRecDepth 4096

namespace Darwin.Exit

def exitSlot : Reloc :=
  ⟨0xd2880010,0xf2a06e30,0x4000,0x371,0x3714000,by decide,by decide,by decide⟩

def linked : List (BitVec 32) :=
  [0xd2880010,0xf2a06e30,0x8b100370,0xf9400210,0xd63f0200,0xd4200000]

theorem transfer (s : State) (target : Word) (h : loaded s.code s.pc linked)
    (bind : readMem s (s.regs 27 + 0x3714000) = target) :
    ∃ t, run 5 s = some t ∧ t.pc = target ∧ t.regs 0 = s.regs 0 ∧
      t.sp = s.sp ∧ t.mem = s.mem ∧ t.code = s.code ∧
      t.regs 30 = s.pc + 20 ∧ loaded t.code (t.regs 30) [0xd4200000] := by
  simp only [linked, loaded] at h
  obtain ⟨a,b,c,d,e,f,_⟩ := h
  refine ⟨called exitSlot s, execute_call (p := exitSlot) s ⟨a,b,c,d,e,trivial⟩,
    (call_pc (p := exitSlot) s).trans bind, rfl, rfl, rfl, rfl, call_lr s, ?_⟩
  rw [call_lr]
  simp only [BitVec.add_assoc] at f
  exact ⟨f,trivial⟩

inductive Outcome where
  | normal (observed : BitVec 8)
  | interrupted
  | diverged
  | returned (state : State)

/-- Assume normal completion preserves the low byte of the C argument.
Handlers may interfere with completion. No case licenses a return. -/
def service (arg : BitVec 32) : Outcome → Prop
  | .normal status => status = arg.extractLsb' 0 8
  | .interrupted | .diverged => True
  | .returned _ => False

/-- Transport every permitted service outcome across the linked tail.
The contract at the service boundary remains a host assumption. -/
theorem outcomes (s : State) (target : Word) (h : loaded s.code s.pc linked)
    (bind : readMem s (s.regs 27 + 0x3714000) = target)
    (t : State) (steps : run 5 s = some t) (outcome : Outcome) :
    service ((t.regs 0).extractLsb' 0 32) outcome ↔
    service ((s.regs 0).extractLsb' 0 32) outcome := by
  obtain ⟨u,runEq,_,arg,_⟩ := transfer s target h bind
  rw [steps] at runEq
  cases Option.some.inj runEq
  rw [arg]

theorem status (s : State) (target : Word) (h : loaded s.code s.pc linked)
    (bind : readMem s (s.regs 27 + 0x3714000) = target)
    (t : State) (steps : run 5 s = some t) (observed : BitVec 8)
    (normal : service ((t.regs 0).extractLsb' 0 32) (.normal observed)) :
    observed = (s.regs 0).extractLsb' 0 8 := by
  simpa [service] using (outcomes s target h bind t steps (.normal observed)).mp normal

theorem no_return (arg : BitVec 32) (t : State) : ¬ service arg (.returned t) := by
  exact id

/-- A synthetic loaded state at the preferred image base. All eight
slot bytes are present. The destination stands for an external call. -/
def demo : State := {
  regs := fun i => if i = 27 then 0x100000000 else if i = 0 then 0xdeadbeef0000002a else 0
  sp := 0x200010000
  pc := 0x10009028c
  code := fun a => if a < 0x10009028c then none else linked[(a - 0x10009028c) / 4]?
  mem := fun a => if a = 0x103714000 then some 128 else
    if 0x103714000 < a ∧ a < 0x103714008 then some 0 else none
}

theorem demo_status :
    loaded demo.code demo.pc linked ∧
    (∀ i < 8, (demo.mem (0x103714000 + i)).isSome) ∧
    ∃ t, run 5 demo = some t ∧ t.pc = 0x80 ∧
      service ((t.regs 0).extractLsb' 0 32) (.normal 42) ∧
      ¬ service ((t.regs 0).extractLsb' 0 32) (.normal 43) := by
  have code : loaded demo.code demo.pc linked := by
    repeat' first | exact True.intro | refine And.intro rfl ?_
  have binding : readMem demo (demo.regs 27 + 0x3714000) = 0x80 := by rfl
  obtain ⟨t,steps,pc,_⟩ := transfer demo 0x80 code binding
  refine ⟨code,?_,t,steps,pc,?_,?_⟩
  · intro i hi
    simp only [demo]
    repeat' first | rfl | omega | split
  · exact (outcomes _ _ code binding t steps _).mpr rfl
  · intro wrong
    have eq := status demo 0x80 code binding t steps 43 wrong
    exact (by decide : (43 : BitVec 8) ≠ 42) eq

end Darwin.Exit
