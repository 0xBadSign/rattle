-- SPDX-License-Identifier: Apache-2.0
import Darwin.ReadAdd
open A64 Darwin.Call Darwin.Stream Darwin.InlineRead Darwin.InlineAdd
namespace Darwin.ReadWrite

def takes (op : Instr) (s : State) : Option State := do
  guard ((s.code s.pc.toNat >>= decode) == some op)
  step s

theorem took {s t : State} {i : Instr} (ok : takes i s = some t) :
    step s = some t ∧ exec s i = t := by
  simp [takes,guard,Option.bind_eq_some_iff] at ok
  obtain ⟨⟨w,hw,d⟩,st⟩ := ok
  exact ⟨st,by simp [step,hw,d] at st; exact st.2⟩

-- The LDUR displacement 400 is -112 as a signed nine-bit offset.
def slot (s : State) := (s.regs 29).toNat - 112
def target (s : State) := (s.regs 29).toNat - 4080

def framed (s : State) (ptr : Word) : Bool :=
  decide (s.sp.toNat + 4080 ≤ (s.regs 29).toNat ∧ ptr.toNat = target s) &&
  present s (slot s) 8

/-- The optimized file-sum example loads its result pointer from FP-112.
    Check the source bytes and require the destination at FP-4080. -/
def FrameSlot (s : State) (addr : Nat) : Prop :=
  s.sp.toNat ≤ addr ∧ addr = target s ∧ addr + 2 ≤ slot s ∧
  slot s + 8 ≤ (s.regs 29).toNat ∧
  (∀ j < 8, (s.mem (slot s+j)).isSome) ∧
  (load s 3 (dataAddress s 29 (signedImm 9 400))).toNat = addr

theorem slot_address {s : State} {addr : Nat} (h : FrameSlot s addr) :
    (dataAddress s 29 (signedImm 9 400)).toNat = slot s := by
  obtain ⟨lo,eq,_,_,_,_⟩ := h
  unfold target at eq
  unfold slot at *
  change ((s.regs 29) + (-112 : Word)).toNat = _
  rw [BitVec.toNat_add,show (-112 : Word).toNat = 18446744073709551504 by decide]
  omega

theorem mapped_pointer {s : State} {addr : Nat} (h : FrameSlot s addr) (i : Nat) (hi : i < 8) :
    let p := dataAddress s 29 (signedImm 9 400) + BitVec.ofNat 64 i
    p.toNat = slot s + i ∧ s.mem p.toNat = some (readByte s p) := by
  have start := slot_address h
  obtain ⟨_,_,_,bound,bytes,_⟩ := h
  have pos : (dataAddress s 29 (signedImm 9 400) + BitVec.ofNat 64 i).toNat = slot s+i := by
    rw [BitVec.toNat_add, start, BitVec.toNat_ofNat, Nat.mod_eq_of_lt (by omega : i < 2^64)]
    exact Nat.mod_eq_of_lt (by omega)
  refine ⟨pos,?_⟩
  have hit := bytes i hi
  unfold readByte
  rw [pos]
  cases e : s.mem (slot s+i) with
  | none => simp [e] at hit
  | some => rfl

theorem pointer_preserved {s u : State} {addr : Nat} (h : FrameSlot s addr)
    (frame : ∀ i, i < addr ∨ addr+2 ≤ i → u.mem i = s.mem i) (i : Nat) (hi : i < 8) :
    let p := dataAddress s 29 (signedImm 9 400) + BitVec.ofNat 64 i
    u.mem (slot s+i) = some (readByte s p) := by
  obtain ⟨eq,byte⟩ := mapped_pointer h i hi
  rw [eq] at byte
  have disjoint := h.2.2.1
  rw [frame _ (Or.inr (by omega))]
  exact byte

def spill (s : State) : Option State := do
  let a ← takes (.ubfm 0 0 0 15) s
  let b ← takes (.orrReg 17 31 0 0) a
  let c ← takes (.ldur 3 10 29 400) b
  guard (framed s (c.regs 10))
  takes (.strPart 1 0 10 0) c

theorem trim (x : Word) (h : x.toNat ≤ 510) : bitfield false x 0 15 = x := by
  apply BitVec.eq_of_toNat_eq
  simp [bitfield,BitVec.toNat_ushiftRight,BitVec.toNat_shiftLeft]
  omega

theorem spill_sound {s t : State} (ok : spill s = some t) (small : (s.regs 0).toNat ≤ 510) :
    run 4 s = some t ∧
    ∃ addr : Word, FrameSlot s addr.toNat ∧ addr.toNat + 2 ≤ 2^64 ∧
      (∀ i, i < addr.toNat ∨ addr.toNat + 2 ≤ i → t.mem i = s.mem i) ∧
      ∀ j < 2, t.mem (addr.toNat+j) = some ((s.regs 0).extractLsb' (8*j) 8) := by
  simp [spill,guard,Option.bind_eq_some_iff] at ok
  obtain ⟨a,pa,b,pb,c,pc,frame,last⟩ := ok
  simp only [framed,Bool.and_eq_true,decide_eq_true_eq] at frame
  obtain ⟨⟨space,addr⟩,presentSlot⟩ := frame
  obtain ⟨sa,ea⟩ := took pa
  obtain ⟨sb,eb⟩ := took pb
  obtain ⟨sc,ec⟩ := took pc
  obtain ⟨st,et⟩ := took last
  have v : c.regs 0 = s.regs 0 := by
    rw [←ec,←eb,←ea]
    exact trim _ small
  refine ⟨by simp [run,sa,sb,sc,st],c.regs 10,?_,?_,?_,?_⟩
  · refine ⟨by rw [addr]; unfold target; omega,addr,?_,?_,present_at presentSlot,?_⟩
    · rw [addr]; unfold target slot; omega
    · unfold slot; omega
    · rw [←ec,←eb,←ea]
      rfl
  · rw [addr]; unfold target; omega
  all_goals have fit : (c.regs 10).toNat + 2 ≤ 2^64 := by rw [addr]; unfold target; omega
  · intro i outside
    rw [←et]
    change (store (nextPc c) 1 (c.regs 10 + 0) (c.regs 0)).mem i = _
    rw [show c.regs 10 + 0 = c.regs 10 by simp]
    rw [store_outside _ 1 (c.regs 10) _ i (show (c.regs 10).toNat + 2 ≤ 2^64 by omega) outside]
    rw [←ec,←eb,←ea]
    rfl
  intro j hj
  rw [←et,←v]
  change (store (nextPc c) 1 (c.regs 10 + 0) (c.regs 0)).mem _ = _
  rw [show c.regs 10 + 0 = c.regs 10 by simp]
  exact store_byte _ 1 (c.regs 10) _ j (show (c.regs 10).toNat + 2 ≤ 2^64 by omega) hj
/-- Check the four instructions immediately after the ADD in the optimized
    file-sum example. The frame offsets are specific to this image.
    The sparse memory model does not check OS write permissions. -/
def readSpill (s : State) (w : Word) : Option State := do
  let t ← readAdd s w
  spill t

theorem read_spill_sound {s u : State} {w : Word} (ok : readSpill s w = some u) :
    atReadRequest s = true ∧
    ∃ t addr, readAdd s w = some t ∧ (t.regs 0).toNat = sumOf w ∧
      run 4 t = some u ∧ FrameSlot t addr ∧ addr + 2 ≤ 2^64 ∧
      (∀ i, i < addr ∨ addr + 2 ≤ i → u.mem i = t.mem i) ∧
      (∀ j < 2, u.mem (addr+j) = some ((BitVec.ofNat 64 (sumOf w)).extractLsb' (8*j) 8)) ∧
      (∀ i < 8, let p := dataAddress t 29 (signedImm 9 400) + BitVec.ofNat 64 i
                t.mem (slot t+i) = some (readByte t p) ∧ u.mem (slot t+i) = t.mem (slot t+i)) := by
  obtain ⟨t,read,stored⟩ := Option.bind_eq_some_iff.mp ok
  obtain ⟨ready,_,_,sum⟩ := read_add_sound read
  have small : (t.regs 0).toNat ≤ 510 := by rw [sum]; unfold sumOf; omega
  obtain ⟨four,a,h,fit,frame,bytes⟩ := spill_sound stored small
  have val : BitVec.ofNat 64 (sumOf w) = t.regs 0 := by rw [←sum]; simp
  rw [val]
  refine ⟨ready,t,a.toNat,read,sum,four,h,fit,frame,bytes,?_⟩
  intro i hi
  obtain ⟨eq,byte⟩ := mapped_pointer h i hi
  rw [eq] at byte
  exact ⟨byte,(pointer_preserved h frame i hi).trans byte.symm⟩

end Darwin.ReadWrite
