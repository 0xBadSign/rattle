-- SPDX-License-Identifier: Apache-2.0
import Darwin.Write.Failure

/-! Two stage-a sites have identical bytes. The proof uses them for both instruction
fetch and the embedded errno table. See WRITE.md for the extraction and assumptions. -/

open A64 Darwin.Call
set_option maxRecDepth 4096

namespace Darwin.Write

def stageWriteSlot : Reloc := ⟨0xd2880310,0xf2a06e30,0x4018,0x371,0x3714018,by decide,by decide,by decide⟩

def errorSlot : Reloc :=
  ⟨0xd2880110,0xf2a06e30,0x4008,0x371,0x3714008,by decide,by decide,by decide⟩
-- Reference table from ethaenall, Foundation #842 (5dcec99d13d1), Apache-2.0.
def reference : List (BitVec 8) := [
  0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 35,
  12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
  24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 11,
  115, 114, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97,
  98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109,
  110, 111, 40, 36, 112, 113, 39, 11, 87, 122, 116, 66,
  71, 71, 71, 71, 71, 37, 38, 22, 13, 13, 5, 5,
  75, 8, 8, 8, 8, 125, 43, 42, 84, 61, 74, 72,
  61, 67, 63, 60, 71, 62, 95, 38, 131, 130, 105, 1]
def stageBytes : List (BitVec 8) := [
  253, 123, 191, 169, 253, 3, 0, 145, 9, 0, 158, 210,
  233, 255, 175, 242, 95, 0, 9, 235, 66, 144, 137, 154,
  16, 3, 136, 210, 48, 110, 160, 242, 112, 3, 16, 139,
  16, 2, 64, 249, 0, 2, 63, 214, 31, 4, 0, 177,
  33, 5, 0, 84, 16, 1, 136, 210, 48, 110, 160, 242,
  112, 3, 16, 139, 16, 2, 64, 249, 0, 2, 63, 214,
  0, 0, 64, 185, 31, 172, 1, 241, 8, 4, 0, 84,
  73, 0, 0, 16, 28, 0, 0, 20, 0, 1, 2, 3,
  4, 5, 6, 7, 8, 9, 10, 35, 12, 13, 14, 15,
  16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27,
  28, 29, 30, 31, 32, 33, 34, 11, 115, 114, 88, 89,
  90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101,
  102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 40, 36,
  112, 113, 39, 11, 87, 122, 116, 66, 71, 71, 71, 71,
  71, 37, 38, 22, 13, 13, 5, 5, 75, 8, 8, 8,
  8, 125, 43, 42, 84, 61, 74, 72, 61, 67, 63, 60,
  71, 62, 95, 38, 131, 130, 105, 1, 41, 1, 0, 139,
  32, 1, 64, 57, 224, 3, 0, 203, 253, 123, 193, 168,
  192, 3, 95, 214]

def little (x : BitVec 32) : List (BitVec 8) :=
  [x.extractLsb' 0 8, x.extractLsb' 8 8, x.extractLsb' 16 8, x.extractLsb' 24 8]

def prefixWords : List (BitVec 32) :=
  frameWords ++ words ++ callWords stageWriteSlot ++ checkWords .compact ++ callWords errorSlot ++
  [0xb9400000] ++ guardWords ++ addressWords

def suffixWords : List (BitVec 32) := lookupWords ++ [negateWord] ++ returnWords

theorem image_match :
    stageBytes = prefixWords.flatMap little ++ reference ++ suffixWords.flatMap little := by decide

def mapped (s : State) : Prop :=
  ∀ i : Nat, i < 220 → s.mem (s.pc.toNat + i) = stageBytes[i]?

theorem mapped_byte {s : State} (image : mapped s) {e : Nat} (inRange : e < 108) :
    s.mem (s.pc.toNat + 92 + e) = reference[e]? := by
  rw [Nat.add_assoc,image _ (by omega),image_match]
  have len : (prefixWords.flatMap little).length = 92 := by decide
  rw [List.append_assoc,List.getElem?_append_right (by omega),len,Nat.add_sub_cancel_left,
    List.getElem?_append_left (show e < reference.length from inRange)]

def linuxResult (e : Nat) : Word :=
  if 107 < e then BitVec.ofNat 64 e
  else BitVec.ofNat 64 (reference[e]?.getD 0).toNat

theorem table_binding {s w : State} (image : mapped s)
    (bound : s.pc.toNat + 220 ≤ 2^64) (pc : w.pc = s.pc + 72)
    (unchanged : ∀ i, s.pc.toNat + 92 ≤ i → i < s.pc.toNat + 200 → w.mem i = s.mem i)
    (e : Nat) : translated w e = linuxResult e := by
  unfold translated linuxResult
  split
  · rfl
  · have he : e < 108 := by omega
    have addr : (w.pc + 20 + BitVec.ofNat 64 e).toNat = s.pc.toNat + 92 + e := by
      rw [pc,BitVec.add_assoc s.pc,show (72 : Word) + 20 = 92 by decide,
          BitVec.toNat_add,BitVec.toNat_add,show (92 : Word).toNat = 92 by rfl,
          BitVec.toNat_ofNat,Nat.mod_eq_of_lt (by omega),Nat.mod_eq_of_lt (by omega),
          Nat.mod_eq_of_lt (by omega)]
    rw [readByte,addr,unchanged _ (by omega) (by omega),mapped_byte image he]
    cases reference[e]? <;> rfl

def pack : List (BitVec 8) → List (BitVec 32)
  | a::b::c::d::xs => (d ++ c ++ b ++ a) :: pack xs
  | _ => []

theorem word_match : pack stageBytes = prefixWords ++ pack reference ++ suffixWords := by decide

theorem split_loaded {code : Nat → Option (BitVec 32)} {pc : Word}
    {xs ys : List (BitVec 32)} (h : loaded code pc (xs ++ ys)) :
    loaded code pc xs ∧ loaded code (pc + BitVec.ofNat 64 (4 * xs.length)) ys := by
  induction xs generalizing pc with
  | nil =>
    simpa [loaded] using h
  | cons x xs ih =>
    rw [List.cons_append,loaded] at h
    obtain ⟨a,b⟩ := ih h.2
    refine ⟨⟨h.1,a⟩,?_⟩
    rw [List.length_cons,Nat.mul_succ,Nat.add_comm,BitVec.ofNat_add,← BitVec.add_assoc]
    exact b

structure Sections (s : State) : Prop where
  enter : loaded s.code s.pc (frameWords ++ words ++ callWords stageWriteSlot)
  test : loaded s.code (s.pc+44) (checkWords .compact)
  accessor : loaded s.code (s.pc+52) (callWords errorSlot)
  exitPair : loaded s.code (s.pc+212) returnWords
  tail : ∀ w : State, w.pc = s.pc+72 → w.code = s.code → Tail w

theorem sections {s : State} (fetch : loaded s.code s.pc (pack stageBytes)) : Sections s := by
  rw [word_match,prefixWords,suffixWords] at fetch
  obtain ⟨before,finish⟩ := split_loaded fetch
  obtain ⟨initial,_⟩ := split_loaded before
  obtain ⟨head,adr⟩ := split_loaded initial
  obtain ⟨head,guard⟩ := split_loaded head
  obtain ⟨head,cell⟩ := split_loaded head
  obtain ⟨head,acc⟩ := split_loaded head
  obtain ⟨entry,test⟩ := split_loaded head
  change loaded s.code (s.pc+200) (lookupWords ++ [negateWord] ++ returnWords) at finish
  obtain ⟨lookupNeg,restorePair⟩ := split_loaded finish
  obtain ⟨lookup,neg⟩ := split_loaded lookupNeg
  rw [BitVec.add_assoc] at restorePair neg
  refine ⟨entry,test,acc,restorePair,?_⟩
  intro w pc code
  constructor <;> rw [pc,code] <;> try rw [BitVec.add_assoc]
  · exact cell.1
  · exact guard
  · exact adr
  · exact lookup
  · exact neg.1
  · exact restorePair

theorem preserved_below {s t u : State} {space err e i : Nat} {lib : Nat → Prop}
    {addr : Word} (sp : t.sp = s.sp - 16) (mem : t.mem = (framed s).mem)
    (reply : CallContract lib Rows.write space err t u addr (.err e))
    (below : i + 16 + space < s.sp.toNat) (privateFree : ¬lib i) :
    u.mem i = s.mem i := by
  have hp : t.sp.toNat + 16 = s.sp.toNat := by
    rw [sp,BitVec.toNat_sub,show (16 : Word).toNat = 16 by rfl]; omega
  rw [write_preserves_program_mem reply i (Or.inl (by omega)) privateFree,
      mem,frame_other (by omega) i (Or.inl (by omega))]

def inTable (s : State) (i : Nat) : Prop := s.pc.toNat+92 ≤ i ∧ i < s.pc.toNat+200
def inSlot (s : State) (i : Nat) : Prop :=
  (slotAddr errorSlot s).toNat ≤ i ∧ i < (slotAddr errorSlot s).toNat+8

structure LoadedStage (s : State) (space : Nat) (lib : Nat → Prop) : Prop where
  instructions : loaded s.code s.pc (pack stageBytes)
  data : mapped s
  bounded : s.pc.toNat + 220 + 16 + space ≤ s.sp.toNat
  slotSpace : (slotAddr errorSlot s).toNat + 8 + 16 + space ≤ s.sp.toNat
  writeSpace : (slotAddr stageWriteSlot s).toNat + 8 + 16 ≤ s.sp.toNat
  saved : ∀ i, (s.sp-16).toNat ≤ i → i < s.sp.toNat → ¬lib i
  shared : ∀ i, inTable s i ∨ inSlot s i → ¬lib i

def restored (s y : State) (result : Word) : Prop :=
  y.pc = s.regs 30 ∧ y.sp = s.sp ∧ y.regs 29 = s.regs 29 ∧ y.regs 30 = s.regs 30 ∧
  y.regs 0 = result

theorem stage_write {s : State} {space : Nat} {lib : Nat → Prop}
    (image : LoadedStage s space lib) (ready : Requires s (space+16)) :
    ∃ t, run 11 s = some t ∧ Requires t space ∧ t.pc = readMem s (slotAddr stageWriteSlot s) ∧
      t.regs 0 = s.regs 0 ∧ t.regs 1 = s.regs 1 ∧
      (t.regs 2).toNat = min (s.regs 2).toNat 0x7ffff000 ∧
      (∀ u err addr n filled, CallContract lib Rows.write space err t u addr (.ok n filled) →
        n ≤ (s.regs 2).toNat ∧ n ≤ 0x7ffff000 ∧
        ∃ y, run 4 u = some y ∧ restored s y (BitVec.ofNat 64 n)) ∧
      (∀ u err addr e, CallContract lib Rows.write space err t u addr (.err e) →
        addr.toNat + 4 ≤ 2^64 →
        ∃ v, run 7 u = some v ∧ v.pc = readMem s (slotAddr errorSlot s) ∧
          v.regs 30 = s.pc + 72 ∧ v.sp = t.sp ∧
          ∀ w, ErrorReturn v w addr → (∀ i, inTable s i → w.mem i = v.mem i) →
            ∃ y, run ((if 107 < e then 4 else 8)+2) w = some y ∧
              restored s y (-linuxResult e)) := by
  have code := sections image.instructions
  obtain ⟨t,runT,r,target,lr,x,y,len,sp,mem,tc,base⟩ :=
    write_entry code.enter ready image.writeSpace rfl
  refine ⟨t,runT,r,target,x,y,len,?_,?_⟩
  · obtain ⟨z,rz,_,_,_,_,_,success⟩ :=
      write_success code.enter code.test code.exitPair ready image.writeSpace rfl
    have eq := Option.some.inj (runT.symm.trans rz)
    subst z
    intro u err addr n filled reply
    have empty : filled = [] := by
      have shape := reply.result.2.1
      rw [write_filledBuffers_empty] at shape
      cases filled with
      | nil => rfl
      | cons => exact False.elim shape
    subst filled
    exact success u lib err n addr image.saved reply
  intro u err addr e reply fit
  have pc := reply.pc.trans lr
  have uc := reply.code.trans tc
  have h : loaded u.code u.pc (checkWords .compact) := by rw [uc,pc]; exact code.test
  have c : loaded u.code (u.pc+8) (callWords errorSlot) := by
    rw [uc,pc,BitVec.add_assoc]; exact code.accessor
  have bound := image.bounded
  have room := image.slotSpace
  obtain ⟨v,rv,vp,vl,vs,vc,vm,finish⟩ :=
    failed_write sp mem r.spAligned (by omega) (by rw [sp];exact image.saved) reply h c fit
  rw [pc,BitVec.add_assoc] at vl
  refine ⟨v,rv,?_,vl,vs,?_⟩
  · rw [vp,base]
    change readMem u (slotAddr errorSlot s) = _
    apply read_same
    intro k hk
    rw [BitVec.toNat_add,Nat.mod_eq_of_lt (by omega)]
    apply preserved_below sp mem reply (by omega)
    exact image.shared _ (Or.inr (by unfold inSlot;omega))
  intro w ret ro
  have wp : w.pc = s.pc + 72 := ret.pc.trans vl
  have tail := code.tail w wp (ret.code.trans (vc.trans tc))
  obtain ⟨z,rz,pz,sz,fz,lz,az⟩ := finish w ret tail
  refine ⟨z,rz,pz,sz,fz,lz,?_⟩
  rw [az,table_binding image.data (by omega) wp]
  intro i lo hi
  rw [ro i ⟨lo,hi⟩,vm]
  exact preserved_below sp mem reply (by omega) (image.shared i (Or.inl ⟨lo,hi⟩))

end Darwin.Write
