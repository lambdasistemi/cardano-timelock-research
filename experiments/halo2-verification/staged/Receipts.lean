/- A receipt for an exact (policy stage, statement, state). The statement includes the
   seed, ballot, proof and inputs. The ledger model assumes a token under the expected
   predecessor policy could only have come from an earlier successful mint. -/
namespace Receipts

variable {Statement State Name : Type}
abbrev Step (s v : Type) := Nat → s → v → Option v

def run (step : Step Statement State) (initial : State) (s : Statement) : Nat → Option State
  | 0 => some initial
  | n + 1 => (run step initial s n).bind (step n s)

inductive Issued (name : Nat → Statement → State → Name)
    (step : Step Statement State) (initial : State) : Nat → Statement → State → Prop where
  | seed (s) : Issued name step initial 0 s initial
  | mint {n previous actual s supplied next} :
    Issued name step initial n previous actual →
    name n previous actual = name n s supplied →
    step n s supplied = some next →
    Issued name step initial (n+1) s next

/-- Assuming receipts bind both statement and state, completing the chain gives exactly
    the result of running the same partial stage functions in order on one statement. -/
theorem issued_follows_verifier {name : Nat → Statement → State → Name}
    {step : Step Statement State} {initial : State}
    (binding : ∀ n s v s' v', name n s v = name n s' v' → s = s' ∧ v = v')
    {n s result} (receipt : Issued name step initial n s result) :
    run step initial s n = some result := by
  induction receipt with
  | seed => rfl
  | mint prior same checked ih =>
    obtain ⟨rfl, rfl⟩ := binding _ _ _ _ _ same
    simpa [run, ih] using checked

#print axioms issued_follows_verifier
end Receipts
